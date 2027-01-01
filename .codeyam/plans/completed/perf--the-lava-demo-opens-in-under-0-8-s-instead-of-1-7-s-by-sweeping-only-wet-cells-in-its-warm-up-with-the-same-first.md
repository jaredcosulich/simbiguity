---
title: "perf -- The lava demo opens in under 0.8 s instead of 1.7 s by sweeping only wet cells in its warm-up, with the same first picture"
mode: backend
createdAt: "2027-01-01T04:48:22Z"
prefix: "perf"
source: manual
---

## Summary

The lava demo takes **1,700 ms** to its first picture, in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`) and in `site/status/demo-health.json`. Only `air` (4.0 s), `house` (3.8 s), `clouds` (3.1 s) and `flagship-room` (2.1 s) are slower, and `breakage`, `surf` and `wind` tie it. Lava's load is not download or compile:

- `simbiguity_lava_wasm.wasm` is 183,413 B (`docs/wasm-size-report.md`).
- `wildfire` loads a wasm of almost the same size (178,785 B) and builds the same layered ground, the same `attach_layered_ground` atlas and the same scanned-atlas stream. It opens in **280 ms**.
- `rivers` (61,329 B, same ground stack) opens in **685 ms**.

So about 1.4 s of the lava load is lava-specific boot work. That work is visible in the boot path. `site/demos/lava/demo.js` → `createLavaController(...).rebuild()` → `lava.scene("channel")` → `lava_new` → `LavaView::new(SceneKind::Channel)` (`crates/simbiguity-lava-wasm/src/scene.rs`), which runs:

- `build_preset_flows` (`crates/simbiguity-lava-wasm/src/presets.rs`). For the default channel this is **35 steps of 6 s** (210 s of simulated flow) on the 48 × 48 grid. Each `LavaFlow::step` takes adaptive explicit substeps, capped at `MAX_SUBSTEPS_PER_STEP = 512` (`crates/simbiguity-lava/src/lib.rs`), so the warm-up can cost up to 17,920 substeps. The stall preset takes 54 steps, and compare steps *two* flows for 36 steps each.
- `init_lava_scene`: the layered ground and atlas bake, two 128 × 128 surface textures, and the glow mesh.
- The volcanic sky lighting, `BlackbodyLut::new`, `build_rheology_curves_json`, and the first `refresh_readouts` and encode.

This plan makes the lava demo open in **under 800 ms**, with the same first picture bit for bit.

## Investigation

- **Measure before changing.** The first step adds a native phase breakdown of `LavaView::new` for each preset: warm-up (with the substep count, summed from `LavaState::substeps_last_step`), scene init, lighting, LUT, rheology JSON and first encode. It runs as an ignored timing test, so the plan's fix goes where the time actually is. The working hypothesis from the code is that the warm-up dominates. Each substep sweeps every one of the 2,304 cells, although after 210 s the lava covers only part of the flank, and most cells are dry bed whose flux is exactly zero.
- **Dry cells contribute nothing.** A cell with zero lava thickness whose four neighbours are also dry exchanges no flux and does not cool, and the CFL limit is taken only over wet faces. So the substep can restrict its sweeps to the wet region plus a one-cell halo: a bounding box, or a maintained active list. This gives a bit-identical result, provided the arithmetic inside the wet region is unchanged, and it is the same fingerprint-proven pattern the surf and avalanche bridges use to skip unchanged work.
- **The wasm size budget is nearly full** (`simbiguity_lava_wasm.wasm` 183,413 B against a 188,000 B ceiling). So this plan does **not** embed a precomputed warm state, which would need tens of kilobytes. Budgets only go down.
- **Shared-link boot.** `rebuild` calls `setKind` and `setVent` after `lava.scene` when the hash differs from the preset defaults. Each call only re-applies vents, with no re-warm, so a shared link costs one build. The bit-identity matrix still covers those hashes.
- **Timing harness.** `measure_interleaved_ratio` and `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run native ratios that hold on arm64 and x86. The browser number comes from the demo-health runner (`scripts/browser-bench/demo-health.js`).

## Key Decisions

- **Same first picture, bit for bit.** For all three presets, the state after the new boot must match today's: `LavaView::fingerprint`, the encoded frame words, the texture bytes and the readouts. Today's full-grid substep stays as a test-only reference (`step_full_grid_reference`), in the same spirit as `lava_incremental_visuals_match_full_rebuild` in `crates/simbiguity-lava-wasm/src/tests.rs`.
- **Fix the measured top phase first.** If the breakdown shows the warm-up is not the top cost, the same bit-identity rule applies to whatever is. Candidates are a one-time LUT or rheology table built at compile time as a `const`, or a lighting bake computed once per preset.
- **The live step benefits too.** The active-region substep is used by `advance_seconds` as well, so the live tick gets cheaper. This plan does not lower the `lava 19.0` / `lava_simd 13.5` ceilings in `site/bench-budget.txt`. A later re-measure may.

## Implementation

### 1. Measure

**Files**: `crates/simbiguity-lava-wasm/src/tests.rs`, `crates/simbiguity-lava/src/tests.rs`

Add `lava_boot_phase_breakdown` (ignored, prints per-phase ms and the warm-up substep count per preset). Add `lava_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`), comparing the new boot with the reference full-grid boot.

### 2. Active-region substeps

**Files**: `crates/simbiguity-lava/src/solver.rs`, `crates/simbiguity-lava/src/solver_flux.rs`, `crates/simbiguity-lava/src/state.rs`

Track the wet bounding box (plus a one-cell halo, grown by the vents). Restrict flux, cooling and CFL sweeps to it, in both the scalar and SIMD paths. A native test proves the result is bit-identical to the full-grid substep over the warm-up of every preset, and over 200 live seconds with a vent shut mid-way.

### 3. Record

Re-run the demo-health load pass and record the new `lava` `loadMs`.

## Reused existing code

- `LavaView::new`, `LavaView::fingerprint`, `LavaView::advance_seconds` (`crates/simbiguity-lava-wasm/src/scene.rs`)
- `build_preset_flows` (`crates/simbiguity-lava-wasm/src/presets.rs`)
- `LavaFlow::step`, `LavaFlow::step_scalar` (`crates/simbiguity-lava/src/lib.rs`), `substep_impl` (`crates/simbiguity-lava/src/solver.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)
- `lava_incremental_visuals_match_full_rebuild` and `lava_view_fingerprints_are_bit_deterministic_and_compare_shows_contrast` (`crates/simbiguity-lava-wasm/src/tests.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lava_active_region_substeps_match_full_grid` | 0 | 0 | target | differing state words after each preset's warm-up and 200 live seconds |
| `lava_boot_matches_legacy_boot` | 0 | 0 | target | differing fingerprint, frame words, texture bytes and readouts for channel, stall and compare |
| `lava_boot_cost_ratio` | ≤ 0.45 | — | target | new `LavaView::new` ÷ full-grid reference, native same-run ratio, default channel preset |
| `lava_load_ms` | ≤ 800 | — | target | demo-health `loadMs` (today 1,700; `wildfire` on the same ground stack: 280) |

## Scenarios to Demonstrate

- Opening the lava demo fresh: the channel flow running 70 % down the flank with dark levées, identical to today, in under 0.8 s
- The compare preset (basalt beside andesite), which today warms two flows, opening as fast as the channel
- The stall preset after its vent shuts, where the active region shrinks to the cooling lobe and the live tick does almost no work