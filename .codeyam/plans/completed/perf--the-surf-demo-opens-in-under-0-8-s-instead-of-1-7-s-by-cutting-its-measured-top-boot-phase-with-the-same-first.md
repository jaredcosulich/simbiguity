---
title: "perf -- The surf demo opens in under 0.8 s instead of 1.7 s by cutting its measured top boot phase, with the same first picture"
mode: backend
createdAt: "2027-01-01T15:56:19Z"
prefix: "perf"
source: manual
---

## Summary

The surf demo takes **1,700 ms** to its first picture. That is its `loadMs` in `site/status/demo-health.json`, and the same `"l":1700` appears in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`). Only `air`, `house`, `clouds` and `flagship-room` are slower. It ties `wind`, `lava` and `breakage`, each of which already has an open-time plan, and surf is the one in that group without one. Download and compile do not explain the time:

- `simbiguity_surf_wasm.wasm` is 256,671 B (`docs/wasm-size-report.md`).
- `rivers` (61,329 B, another shallow-water coast) opens in **685 ms**. `wildfire` (178,785 B, a heavier bridge than rivers) opens in **280 ms**.

So about a second of surf's load is surf-specific boot work, and the boot path shows where it goes. `site/demos/surf/demo.js` → `createSurfController(...).rebuild()` (`site/demos/surf/controller.js`) → `surf.scene(state.preset)` (default `plunging`, `site/demos/surf/state.js`) → `SurfView::new` (`crates/simbiguity-surf-wasm/src/scene.rs`), which runs:

- `build_preset_surf` (`crates/simbiguity-surf-wasm/src/presets.rs`): **75 warm-up steps** of `SurfZone::step` at `dt = 0.2 s` on the 72 × 56 grid, or **135** for the sandbar presets (`rip`, `longshore`). Each step runs `step_circulation` (`crates/simbiguity-surf/src/circulation.rs`) with up to 16 CFL momentum substeps, then `update_instantaneous_surface` and two `advect_tracer` passes (foam and dye) (`crates/simbiguity-surf/src/sim.rs`).
- `Look::teaching(...).apply_to_scene`, `create_surf_textures`, `init_scene_meshes`, `init_scene_instances`.
- `apply_coastal_lighting` (`crates/simbiguity-surf-wasm/src/lighting.rs`).
- The first `bake_beach_textures_cached` and `bake_water_textures_cached` (`crates/simbiguity-surf-wasm/src/textures.rs`, `crates/simbiguity-surf-wasm/src/water_textures.rs`), then `water_texture_hashes` and `refresh_readouts`.

This plan makes the surf demo open in **under 800 ms**, with the same first picture bit for bit.

## Investigation

- **Measure before changing.** Step one adds a native phase breakdown of `SurfView::new` for each of the four presets. The phases are warm-up (with the total momentum substep count), look and texture creation, meshes and instances, lighting, beach bake, water bake, and readouts plus the first encode. The breakdown is an ignored timing test. The fix then goes where the time actually is, the way the completed wind, breakage and light-in-the-air open-time plans did.
- **Warm-up hypothesis.** The warm-up exists to develop wave setup, rip jets, foam trails and wet swash sand before the first frame. Its cost is `warmup_steps × substeps × (circulation + surface + 2 tracer passes)`, at full grid every substep. Cheap candidates that keep the result bit-identical:
  - Forcing terms that depend only on the bed and the fixed swell (for example the wave-height and radiation-stress forcing that `wave_field.rs` / `breaking.rs` derive while swell and bed are unchanged) can be computed once per warm-up rather than every step, if the breakdown shows they are recomputed. The values must be identical.
  - Advecting dye on steps before the first `inject_dye` (`presets.rs`: steps 55 / 95 for `rip`, 30 / 52 for `longshore`, never for `plunging` / `spilling`) moves an all-zero field. Skipping that advection while the field is exactly zero changes nothing.
- **Bake hypothesis.** If the breakdown puts the first texture bakes on top, the completed surf bake plans already give `SurfTexCache` dry-sand skipping for the *live* path. The boot path may still pay full-resolution work that could reuse those kernels (`water_bake_prep.rs`, `water_kernels.rs`).
- **The wasm size budget leaves little room** (256,671 B against a 264,500 B ceiling), so this plan does **not** embed a precomputed warm state. Budgets only go down.
- **Timing harness.** `measure_interleaved_ratio` and `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run native ratios. The browser number comes from the demo-health runner (`scripts/browser-bench/demo-health.js`).

## Key Decisions

- **Same first picture, bit for bit.** For all four presets, the state after the new boot must equal today's: `SurfView::fingerprint`, the encoded frame words, every texture's bytes, `water_hashes` and the readouts. Today's boot stays as a test-only reference (`surf_view_new_reference`). The existing bit-identity tests in `crates/simbiguity-surf-wasm/src/scene.rs` and `crates/simbiguity-surf-wasm/src/determinism.rs` keep passing unchanged.
- **Fix the measured top phase first.** If the warm-up is not the top cost, the same bit-identity rule applies to whatever is.
- **The live tick must not get slower.** The `surf 60.0` / `surf_simd 40.0` ceilings in `site/bench-budget.txt` stay. If a warm-up change also speeds up the live `SurfZone::step`, a later re-measure may lower them. This plan does not.
- **Shared links.** When the hash overrides a physical preset parameter, `rebuild` re-applies it after `surf.scene` (see `controller.js`). The bit-identity matrix covers at least one such hash per preset, so a shared link does not pay a second warm-up.

## Implementation

### 1. Measure

**Files**: `crates/simbiguity-surf-wasm/src/scene.rs` (test module)

Add `surf_boot_phase_breakdown` (ignored, prints per-phase ms and substep counts for each preset). Add `surf_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`), comparing the new `SurfView::new` with `surf_view_new_reference`.

### 2. Cut the top phase

**Files**: depending on the breakdown, `crates/simbiguity-surf/src/sim.rs`, `crates/simbiguity-surf/src/circulation.rs`, `crates/simbiguity-surf/src/tracers.rs`, `crates/simbiguity-surf-wasm/src/presets.rs`, `crates/simbiguity-surf-wasm/src/textures.rs`, `crates/simbiguity-surf-wasm/src/water_textures.rs`

Apply the bit-identical optimisation to the dominant phase, in both the scalar and SIMD paths.

### 3. Record

Re-run the demo-health load pass and record the new `surf` `loadMs`.

## Reused existing code

- `SurfView::new`, `SurfView::fingerprint` (`crates/simbiguity-surf-wasm/src/scene.rs`)
- `build_preset_surf`, `build_bathymetry` (`crates/simbiguity-surf-wasm/src/presets.rs`)
- `SurfZone::step`, `SurfZone::step_scalar` (`crates/simbiguity-surf/src/sim.rs`), `step_circulation` (`crates/simbiguity-surf/src/circulation.rs`)
- `SurfTexCache`, `bake_beach_textures_cached`, `bake_water_textures_cached`
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `surf_boot_matches_legacy_boot` | 0 | 0 | target | differing fingerprint, frame words, texture bytes, water hashes and readouts for plunging, rip, spilling and longshore |
| `surf_boot_cost_ratio` | ≤ 0.45 | — | target | new `SurfView::new` ÷ reference, native same-run ratio, `plunging` |
| `surf_load_ms` | ≤ 800 | — | target | demo-health `loadMs` (today 1,700; `rivers` 685, `wildfire` 280) |

## Scenarios to Demonstrate

- Opening the surf demo fresh: backlit plunging breakers, whitewater bores and glossy wet swash sand, identical to today, in under 0.8 s
- The rip preset, which today warms for 135 steps, opening with its Rhodamine dye plume already out past the sandbar just as fast
- Switching presets in the open demo, with each rebuild correspondingly quicker