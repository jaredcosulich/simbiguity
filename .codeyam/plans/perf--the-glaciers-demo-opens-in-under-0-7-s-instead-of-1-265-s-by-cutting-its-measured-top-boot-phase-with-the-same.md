---
title: "perf -- The glaciers demo opens in under 0.7 s instead of 1.265 s by cutting its measured top boot phase, with the same first picture"
mode: backend
createdAt: "2027-01-01T16:56:25Z"
prefix: "perf"
source: manual
---

## Summary

The glaciers demo takes **1,265 ms** to its first picture in `site/status/demo-health.json` (`"slug": "glaciers"`, `"loadMs": 1265`). It was the same 1,265 ms in the v0.6.0 and v0.4.0 release runs (`site/status/history/v0.6.0.jsonl`, `"d":"glaciers","l":1265`). Its ground stack is the one `wildfire` and `rivers` use:

- `GlacierView::new` calls `attach_layered_ground` with a 36-cell, 5-level clipmap (`crates/simbiguity-glaciers-wasm/src/scene.rs`).
- `site/demos/glaciers/demo.js` streams the same scanned terrain atlas with `streamTerrainScannedAtlas`, and it does that after `controller.rebuild()`.
- The wasm is 175,901 B (`docs/wasm-size-report.md`). `wildfire` is 178,785 B and opens in **280 ms**. `rivers` opens in **685 ms**.

So roughly 0.6 to 1.0 s of the glaciers load is glacier-specific boot work inside `glaciers_new` → `GlacierView::new(SceneKind::Grow)`. Grow is the default in `site/demos/glaciers/state.js`. That call runs:

- **The spin-up.** `build_preset_glacier` → `spin_up_preset_glacier` (`crates/simbiguity-glaciers-wasm/src/presets.rs`):
  - Grow seeds snowfields and runs **26 × `Glacier::step_years(5.0)`**, 130 simulated years on the 48 × 48 grid.
  - Retreat runs 28 × 5 y and then 10 × 10 y.
  - Carve runs 16 × 5 y and then 32 × (5 y plus `apply_carving_step`).
  - Each `step_years` splits into CFL-limited substeps (`DIFFUSION_CFL · dx² / max_diffusivity`, up to `MAX_SUBSTEPS_PER_STEP = 2048`, `crates/simbiguity-glaciers/src/solver.rs` and `glacier.rs`). Every call ends with a full `refresh_diagnostics` pass (`crates/simbiguity-glaciers/src/diagnostics.rs`), but the spin-up reads the result only at `record_terminus`.
- **Scene setup.** `Look::realistic`, `attach_layered_ground`, `create_surface_texture`, the clipmap `update_layered` over `GlacierGroundHeightfield`, `bake_glacier_texture` (`textures.rs`) and `apply_alpine_lighting`.
- **Readouts and the first wire write.** `refresh_readouts` and `write_wire`.

In test builds the spin-up is memoised per preset (`preset_cache_tests.rs`). Production deliberately runs it on every construction.

This plan makes the glaciers demo open in **under 700 ms**, with the same first picture bit for bit.

## Investigation

- **Measure before changing.** Nothing says which phase costs the time. Step one adds a native phase breakdown of `GlacierView::new` for each preset. It reports:
  - the spin-up, with total substeps, the largest substep count in any one `step_years` call, and the time spent in `refresh_diagnostics`
  - the carving steps (Carve)
  - the ground and clipmap
  - the texture bake
  - lighting, the readouts and the first `write_wire`

  It runs as an ignored timing test. The fix goes where the time is.
- **Spin-up candidates, all bit-identical:**
  - **Diagnostics the spin-up never reads.** `run_substep_impl` recomputes `surface` itself before the fluxes. If `refresh_diagnostics` writes only fields that stepping never reads, running it once before `record_terminus` and once at the end gives the same state. Add a native test that compares every `GlacierState` field and every diagnostic after each preset's spin-up, against today's path. It proves or rules out the idea before anything ships.
  - **A cheaper substep.** `compute_face_fluxes` and `apply_flux_limiter_and_update` are already SIMD and bit-identical to the scalar twin (`step_scalar`). Any reuse of buffers across substeps must keep that equality. `glaciers_256_simd_speedup` in `site/bench-budget.txt` must stay ≥ 1.2.
- **Scene candidates.** If the breakdown shows the clipmap or the texture bake on top, make them share one pass over the heightfield. This is the same discipline as `avalanche_incremental_visuals_match_full_rebuild` in `crates/simbiguity-avalanche-wasm/src/tests.rs`.
- **No precomputed state.** The wasm is 2,099 B under its 178,000 B ceiling. A warmed 48 × 48 f64 thickness field plus bed is about 36 KB, so embedding one is ruled out. Size budgets only go down.
- **Timing harness.** `measure_interleaved_ratio` and `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run native ratios. The browser number comes from `scripts/browser-bench/demo-health.js`.

## Key Decisions

- **Same first picture, bit for bit.** For all three presets, the new boot must match today's on:
  - `GlacierView::fingerprint`
  - the first `write_wire` bytes and the surface texture bytes
  - the readout text, including the terminus history used by the retreat markers

  The matrix also covers a shared link that calls `glaciers_set_climate` and `glaciers_advance` after `glaciers_new`. Today's constructor stays as a test-only reference (`legacy_new`).
- **Fix the measured top phase first.** If the spin-up is not the largest phase, the same rule applies to whichever phase is.
- **The live step benefits, but is not budgeted here.** The `glaciers 3.0` / `glaciers_simd 3.0` ceilings in `site/bench-budget.txt` are unchanged.

## Implementation

### 1. Measure

**File**: `crates/simbiguity-glaciers-wasm/src/tests.rs`

- Add `glaciers_boot_phase_breakdown`. It is ignored, and prints per-phase ms and substep counts per preset.
- Add `glaciers_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`): the new `GlacierView::new` ÷ `legacy_new` for Grow. It has to bypass the `cfg(test)` memoisation so that it times a real spin-up.

### 2. Cut the top phase

**Files**: `crates/simbiguity-glaciers-wasm/src/presets.rs`, `crates/simbiguity-glaciers-wasm/src/scene.rs`, `crates/simbiguity-glaciers/src/glacier.rs`, `crates/simbiguity-glaciers/src/diagnostics.rs`

Apply the fix the breakdown points to. A native test proves the warmed glacier state is bit-identical to today's for every preset, and that it still matches after 50 more live years through `advance_years`.

### 3. Record

Re-run the demo-health load pass and record the new `glaciers` `loadMs` in `site/status/demo-health.json`.

## Reused existing code

- `GlacierView::new`, `GlacierView::fingerprint`, `GlacierView::advance_years`, `GlacierView::write_wire` (`crates/simbiguity-glaciers-wasm/src/scene.rs`)
- `build_preset_glacier`, `spin_up_preset_glacier`, `record_terminus` (`crates/simbiguity-glaciers-wasm/src/presets.rs`)
- `Glacier::step_years`, `Glacier::step_scalar` (`crates/simbiguity-glaciers/src/glacier.rs`)
- `glaciers_grow_six_frame_command_fingerprint_matches_repeat`, `all_three_presets_construct_and_encode` (`crates/simbiguity-glaciers-wasm/src/tests.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `glaciers_boot_matches_legacy_boot` | 0 | 0 | target | differing fingerprint, wire bytes, texture bytes, readouts and terminus history; 3 presets plus set_climate / advance links |
| `glaciers_warm_state_matches_legacy_warm_state` | 0 | 0 | target | differing state and diagnostic words after each spin-up and after 50 live years |
| `glaciers_boot_cost_ratio` | ≤ 0.5 | — | target | new `GlacierView::new` ÷ `legacy_new`, native same-run ratio, Grow |
| `glaciers_load_ms` | ≤ 700 | — | target | demo-health `loadMs` (today 1,265; `wildfire` on the same ground stack: 280) |
| `glaciers_256_simd_speedup` | ≥ 1.2 | — | advisory | existing floor in `site/bench-budget.txt`, must still hold |

## Scenarios to Demonstrate

- The glaciers demo's growing valley tongue at its first picture, identical to today's, with the status page showing its load time under 0.7 s
- The warming-century preset opening with the same dated terminus markers as before
- The carve preset opening on the same U-shaped trough as before