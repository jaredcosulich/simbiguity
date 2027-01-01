---
title: "perf -- The dunes demo opens in under 0.7 s instead of 1.41 s by cutting its measured top boot phase, with the same first picture"
mode: backend
createdAt: "2027-01-01T06:50:24Z"
prefix: "perf"
source: manual
---

## Summary

The dunes demo takes **1,410 ms** to its first picture, in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`, `"d":"dunes","l":1410`) and in `site/status/demo-health.json`. It was the same 1,410 ms in v0.5.0. Its ground stack is the one `wildfire` uses, and wildfire opens in a fifth of the time:

- `simbiguity_aeolian_wasm.wasm` is 208,030 B, and `wildfire`'s wasm is 178,785 B (`docs/wasm-size-report.md`).
- Both call `attach_layered_ground` with a 36-cell, 5-level clipmap and stream the same scanned terrain atlas (`streamTerrainScannedAtlas` in `site/demos/dunes/demo.js`).
- `wildfire` opens in **280 ms**, and `rivers` (61,329 B, same ground stack) in **685 ms**.

So about 1.1 s of the dunes load is dunes-specific boot work inside `aeolian.scene(state.scene)` → `aeolian_new` → `AeolianView::new(SceneKind::Barchans)` (`crates/simbiguity-aeolian-wasm/src/scene.rs`). That call runs:

- `build_preset_field` → `warm_preset_field` (`crates/simbiguity-aeolian-wasm/src/presets.rs`). For the default barchans this is **28 × `DuneField::advance(43,200 s)`** (14 simulated days) on the 64 × 64 grid. Each advance splits into up to 32 Werner slab substeps (`field_step.rs`), so the warm-up can cost up to 896 substeps. WindReversal takes 30 advances, BelowThreshold 24 plus a second `DuneField::new`, and SnowFence 10 of 2 h.
- Scene setup: `apply_sky_and_lights`, `Look::realistic`, `attach_layered_ground`, the clipmap `update_layered` over `DunesGroundHeightfield`, `create_dune_texture` + `bake_dune_texture`, the saltation ribbons, and for SnowFence the fence mesh and wood texture.
- `refresh_readouts` and the first encode.

This plan makes the dunes demo open in **under 700 ms**, with the same first picture bit for bit.

## Investigation

- **Measure before changing.** Nothing in the code says which phase costs the 1.1 s, so the first step adds a native phase breakdown of `AeolianView::new` for each preset. It reports the warm-up (with the substep count summed per advance, and whether each advance took `advance_flat_x_uniform` or `advance_general`), the ground and clipmap, the dune texture bake, the ribbons, the readouts and the first encode. It runs as an ignored timing test. The fix goes where the time is.
- **Warm-up path.** The barchan warm-up runs with wind from 270° and a uniform u* of 0.48 m/s, no bedrock and no obstacles, so it should take the `advance_flat_x_uniform` SIMD fast path. That holds only if `wind_dir_from_deg(270.0)` gives |y| ≤ 1e-12, which the breakdown will confirm. If it falls to `advance_general`, the fix is to make the fast-path test hold for this exact direction. Both paths are already bit-identical to `advance_scalar` by construction, so the heights would not change.
- **Candidate fixes, all bit-identical.**
  - Skip per-substep work the warm-up never reads: readout summaries (`refresh_summary`) and the shadow recompute when no cell moved.
  - Bake the dune texture and the clipmap from one pass over the field instead of two.
  - Build the ribbon mesh with capacity reserved up front.

  Each is proven by the fingerprint and texture-byte matrix below. The same incremental-equals-full discipline is already used in `simbiguity-avalanche-wasm` (`avalanche_incremental_visuals_match_full_rebuild`).
- **No precomputed state.** The wasm is 4,970 B under its 213,000 B ceiling (`docs/wasm-size-report.md`). A precomputed warm 64 × 64 f64 field is 32 KB, so embedding one is ruled out. Budgets only go down.
- **Timing harness.** `measure_interleaved_ratio` and `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run native ratios. The browser number comes from the demo-health runner (`scripts/browser-bench/demo-health.js`).

## Key Decisions

- **Same first picture, bit for bit.** For all four presets, the new boot must match today's on `AeolianView::fingerprint`, the encoded frame words, the dune texture bytes, the ribbon mesh data and the readout text. The matrix also covers shared-link hashes that call `setMaterial` and `setWind` after `scene`. Today's constructor stays as a test-only reference (`legacy_new`).
- **Fix the measured top phase first.** If the warm-up is not the largest phase, the same rule applies to whichever phase is.
- **The live tick benefits, but is not budgeted here.** Warm-up savings in `DuneField::advance` also speed up `advance_hours`. This plan does not change the `dunes 3.0` / `dunes_simd 3.0` ceilings in `site/bench-budget.txt`.

## Implementation

### 1. Measure

**File**: `crates/simbiguity-aeolian-wasm/src/tests.rs`

Add `dunes_boot_phase_breakdown` (ignored; prints per-phase ms, substep counts and the advance path per preset) and `dunes_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`: new `AeolianView::new` ÷ `legacy_new`, barchans).

### 2. Cut the top phase

**Files**: `crates/simbiguity-aeolian-wasm/src/scene.rs`, `crates/simbiguity-aeolian-wasm/src/presets.rs`, `crates/simbiguity-aeolian/src/field_step.rs`

Apply the fix the breakdown points to, from the candidates above. A native test proves the warmed `DuneField` heights are bit-identical to today's for every preset, and that 48 live hours after boot still match.

### 3. Record

Re-run the demo-health load pass and record the new `dunes` `loadMs` in `site/status/demo-health.json`.

## Reused existing code

- `AeolianView::new`, `AeolianView::fingerprint`, `AeolianView::advance_hours` (`crates/simbiguity-aeolian-wasm/src/scene.rs`)
- `build_preset_field`, `warm_preset_field`, `wind_dir_from_deg` (`crates/simbiguity-aeolian-wasm/src/presets.rs`)
- `DuneField::advance`, `DuneField::advance_scalar` (`crates/simbiguity-aeolian/src/field_step.rs`)
- `barchans_fingerprint_is_bit_deterministic` (`crates/simbiguity-aeolian-wasm/src/tests.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `dunes_boot_matches_legacy_boot` | 0 | 0 | target | differing fingerprint, frame words, texture bytes, ribbon mesh and readouts; 4 presets plus setMaterial / setWind hashes |
| `dunes_warm_field_matches_legacy_warm_field` | 0 | 0 | target | differing height words after each preset's warm-up and 48 live hours |
| `dunes_boot_cost_ratio` | ≤ 0.5 | — | target | new `AeolianView::new` ÷ `legacy_new`, native same-run ratio, barchans |
| `dunes_load_ms` | ≤ 700 | — | target | demo-health `loadMs` (today 1,410; `wildfire` on the same ground stack: 280) |

## Scenarios to Demonstrate

- The dunes demo's barchan field at its first picture, identical to today's, with the status page showing its load time under 0.7 s
- The snow-fence preset opening to the same lee drift as before
- A shared link switching to snow with a changed wind, opening to the same picture as before