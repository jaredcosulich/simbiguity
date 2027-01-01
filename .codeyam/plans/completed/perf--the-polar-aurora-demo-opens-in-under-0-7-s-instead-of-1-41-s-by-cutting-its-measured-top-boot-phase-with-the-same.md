---
title: "perf -- The polar aurora demo opens in under 0.7 s instead of 1.41 s by cutting its measured top boot phase, with the same first picture"
mode: backend
createdAt: "2027-01-01T15:56:19Z"
prefix: "perf"
source: manual
---

## Summary

The polar aurora demo takes **1,410 ms** to its first picture. That is its `loadMs` in `site/status/demo-health.json`, and the same `"l":1410` appears in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`). Its wasm is a mid-sized bridge: `simbiguity_aurora_wasm.wasm` is 187,623 B (`docs/wasm-size-report.md`). `wildfire`, at almost the same size (178,785 B), opens in **280 ms**. So about 1.1 s of the aurora load is aurora-specific boot work. No queued or completed plan targets aurora's open time. The completed `perf--the-polar-aurora-s-live-step-rebuilds-and-re-uploads-only-the-curtains-that-moved` plan made the *live* step cheaper and did not touch boot.

The boot path is `site/demos/aurora/demo.js` → `createAuroraController(...).rebuild()` (`site/demos/aurora/controller.js`) → `aurora.scene(state.preset)` (default `quiet`, a fjord preset, `site/demos/aurora/state.js`) → `AuroraView::new` (`crates/simbiguity-aurora-wasm/src/scene.rs`), which runs:

- `AuroraCurtainSim::new` with `ray_count: 96` (`crates/simbiguity-aurora/src/curtain.rs`), then **35 warm-up steps** of 0.1 s "so Kelvin–Helmholtz folds & Alfvénic rays are developed".
- `DipoleBottleState::new` and `SpectralPrimaries::compute` (`crates/simbiguity-aurora-wasm/src/spectral.rs`), including `build_srgb_u8_thresholds`.
- `configure_aurora_look` and then `build_fjord_scene` (`crates/simbiguity-aurora-wasm/src/fjord_view.rs`). That covers the `64 × 64` terrain mesh from `fjord_height` (4-octave `ridged_fbm`) in `build_fjord_terrain_mesh`, the `128 × 128` `bake_fjord_terrain_texture`, `bake_water_normal_map` (64²), `build_fjord_water_mesh`, the first `bake_water_reflection_texture` (96²), the curtain meshes (`curtain_mesh.rs`) and the `192 × 48` curtain texture (`curtain_texture.rs`), and `build_starfield_positions` (`fjord.rs`).
- `sync_fjord`: the first curtain re-bake and readouts.

This plan makes the aurora demo open in **under 700 ms**, with the same first picture bit for bit.

## Investigation

- **Measure before changing.** Step one adds a native phase breakdown of `AuroraView::new` for each preset. The phases are sim construction, warm-up, spectral primaries, look, terrain mesh, terrain texture, water normal map, water mesh, water reflection, curtain mesh plus texture, starfield, and `sync_fjord` plus the first encode. The breakdown is an ignored timing test. The fix goes where the time actually is.
- **Static fjord content is preset-independent.** `build_fjord_terrain_mesh`, `bake_fjord_terrain_texture` and `bake_water_normal_map` take no preset or sim input (see their signatures in `fjord.rs` / `water.rs`). Today they are rebuilt from noise on every boot and every preset switch. `fjord_height` is evaluated for every terrain vertex and, through the texture bake, for `128²` texels, each with 4 octaves of value noise. If these phases dominate, the terrain texture can reuse the heights the mesh already sampled wherever the grids coincide, and cache the static assets across `rebuild`, provided the bytes are identical.
- **Warm-up.** 35 steps × 96 rays is small, but the breakdown will show whether `AuroraCurtainSim::step` (`curtain.rs`) recomputes per-ray emission profiles (`emission.rs`) that depend only on `kp` and `E0`, which are constant during the warm-up. If it does, computing them once is bit-identical.
- **Water reflection** is view-dependent, and the completed live-step plan already skips re-bakes while the eye is still. At boot it is baked once, and possibly again inside `sync_fjord`. The breakdown will show whether the boot pays for it twice.
- **The wasm size budget** (`site/pkg-budget/simbiguity_aurora_wasm.txt`; 187,623 B measured against a 191,500 B ceiling) rules out embedding baked textures. Budgets only go down.
- **Timing harness.** `measure_interleaved_ratio` and `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run native ratios. The browser number comes from `scripts/browser-bench/demo-health.js`.

## Key Decisions

- **Same first picture, bit for bit.** For every preset (the fjord presets and `Dipole`), the state after the new boot must equal today's: `aurora_fingerprint`, the encoded frame words, every texture's bytes, the mesh vertex buffers and the readouts. Today's boot stays as a test-only reference (`aurora_view_new_reference`). The existing determinism tests in `crates/simbiguity-aurora-wasm/src/tests.rs` and `crates/simbiguity-aurora-wasm/src/determinism.rs` pass unchanged.
- **Fix the measured top phase first.** Whatever the breakdown ranks first gets the bit-identical fix. The hypotheses above are only candidates.
- **The live tick must not regress.** The `aurora 3.0` / `aurora_simd 3.0` ceilings in `site/bench-budget.txt` stay as they are.

## Implementation

### 1. Measure

**Files**: `crates/simbiguity-aurora-wasm/src/tests.rs`

Add `aurora_boot_phase_breakdown` (ignored, prints per-phase ms per preset). Add `aurora_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`), comparing the new `AuroraView::new` with `aurora_view_new_reference`.

### 2. Cut the top phase

**Files**: depending on the breakdown, `crates/simbiguity-aurora-wasm/src/fjord.rs`, `crates/simbiguity-aurora-wasm/src/water.rs`, `crates/simbiguity-aurora-wasm/src/fjord_view.rs`, `crates/simbiguity-aurora-wasm/src/scene.rs`, `crates/simbiguity-aurora/src/curtain.rs`, `crates/simbiguity-aurora/src/emission.rs`

Apply the bit-identical optimisation, with a byte-equality test against the reference for each asset it touches.

### 3. Record

Re-run the demo-health load pass and record the new `aurora` `loadMs`.

## Reused existing code

- `AuroraView::new`, `configure_aurora_look` (`crates/simbiguity-aurora-wasm/src/scene.rs`)
- `build_fjord_scene`, `refresh_fjord_visuals` (`crates/simbiguity-aurora-wasm/src/fjord_view.rs`)
- `build_fjord_terrain_mesh`, `bake_fjord_terrain_texture`, `build_starfield_positions` (`crates/simbiguity-aurora-wasm/src/fjord.rs`)
- `bake_water_normal_map`, `bake_water_reflection_texture` (`crates/simbiguity-aurora-wasm/src/water.rs`)
- `AuroraCurtainSim::new`, `AuroraCurtainSim::fingerprint` (`crates/simbiguity-aurora/src/curtain.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `aurora_boot_matches_legacy_boot` | 0 | 0 | target | differing fingerprint, frame words, texture bytes, mesh buffers and readouts for every preset |
| `aurora_boot_cost_ratio` | ≤ 0.45 | — | target | new `AuroraView::new` ÷ reference, native same-run ratio, `quiet` preset |
| `aurora_load_ms` | ≤ 700 | — | target | demo-health `loadMs` (today 1,410; `wildfire` at a similar wasm size: 280) |

## Scenarios to Demonstrate

- Opening the aurora demo fresh: green-and-violet curtains folding over the night-time fjord and mirrored in the water, identical to today, in under 0.7 s
- Switching from the quiet preset to a storm preset, with the static fjord reused so only the curtains rebuild
- The dipole preset opening just as quickly