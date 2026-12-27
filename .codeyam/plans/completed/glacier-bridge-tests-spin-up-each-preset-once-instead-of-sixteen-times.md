---
title: "Glacier bridge tests spin up each preset once instead of sixteen times"
mode: backend
createdAt: "2026-12-26T22:36:14Z"
source: manual
---

## Summary

The three slowest tests in the workspace are all in `crates/simbiguity-glaciers-wasm/src/tests.rs`. In the 49m17s cargo run of 2026-12-25 they took: `wire_round_trip_encodes_identical_commands` 10m32s, `all_three_presets_construct_and_encode` 10m30s and `retreat_history_and_carve_trough_invariants` 9m48s. Over three days `speed-history --kind slow-tests` lists them first, at about 55 minutes each over 5 runs. The time is not lost to a missing opt-level override. It is the multi-century glacier spin-up that `build_preset_glacier` runs for each preset, about 130 simulated years for Grow and about 240 for Retreat or Carve, over a 48x48 grid with CFL-limited substeps. That spin-up runs 16 times across the bridge's test binary, and no construction is shared. The spin-up is deterministic. This plan therefore builds each preset's warmed-up glacier once per test process and clones it after that, which cuts 16 spin-ups to 3. Every output stays byte-identical, including the Grow golden fingerprint that `site/integration/frame-wasm.test.js` shares.

## Investigation

- **Where the time goes.** `GlacierView::new` (`crates/simbiguity-glaciers-wasm/src/scene.rs:51`) first calls `build_preset_glacier(kind)` (`crates/simbiguity-glaciers-wasm/src/presets.rs:126`). That function builds a 48x48 valley with dx = 166.7 m, then steps the glacier: Grow 26 x 5 yr, Retreat 28 x 5 yr plus 5 x (10+10) yr, Carve 16 x 5 yr plus 32 x (5 yr + `apply_carving_step`). Each `step_years` call splits into CFL substeps (`sub_dt = 0.18·dx²/D_max`, capped at 2048 per call). The coverage hit counts in `.codeyam/test-cache/simbiguity-glaciers-wasm.json` show over 1.2 billion solver calls, among them `deformational_diffusivity_x2` 304M and `run_substep_impl` 215M. Opt-0 code in the wasm crate itself accounts for about 0.13 billion (`clamp_f64` 91M, the `sample_grid` helpers about 9M each).
- **(a) does not hold.** `Cargo.toml:217-223` already sets `opt-level = 3` for `simbiguity-glaciers` in both dev and release. The solver lives in that crate, so it already runs optimised. `simbiguity-glaciers-wasm` has no override. Only `simbiguity-quakes-wasm` (`Cargo.toml:282`) has one among the bridges. Adding an override would speed up only the roughly 0.13 billion bake and sampling calls.
- **(b) holds.** Per-test time grows with the number of constructions. Tests with one Grow construction took about 193 s. Tests with two took 350–393 s. Retreat+Carve took 588 s. Grow+Retreat+Carve, the three slow tests named above, took 630–632 s. Across the binary there are 10 Grow, 3 Retreat and 3 Carve constructions, and none is reused. Neighbouring tests that construct views include `glaciers_grow_six_frame_command_fingerprint_matches_repeat`, `c_abi_lifecycle_errors_and_determinism`, `glaciers_wire_frame_overhead_ratio`, `glaciers_camera_only_wire_bytes` and `scene_kind_defaults_and_set_climate_params`.
- **Coverage and contention multiply the time.** The cached run's `invoked_command` is `sh scripts/coverage-workspace.sh` (`cargo llvm-cov --workspace`), with `timing_shared_by: 117` and a peak overlap of 7. An uninstrumented spin-up should take well under a second per preset. The ignored budget test in `crates/simbiguity-glaciers/tests/acceptance.rs` holds a 256x256 one-year step to at most 8 ms. Instrumentation and contention turn that into about 190–300 s per construction. Removing repeated spin-ups is the only change that helps under every one of those conditions.
- **Cloning is already possible.** `Glacier`, `Heightfield` (`crates/simbiguity-terrain/src/state.rs:85`) and `TerminusRecord` derive `Clone`. The repo has no test-fixture `OnceLock` yet. `OnceLock` is used only for render lookup tables (for example `crates/simbiguity-render/src/ltc.rs:59`).

## Key Decisions

- **Memoise inside `build_preset_glacier`, not in each test.** One process-wide `OnceLock` per `SceneKind`, holding the `(Glacier, Heightfield, Vec<f64>, Vec<TerminusRecord>)` result, covers `GlacierView::new` and the C-ABI `glaciers_new` path in one place. Each call returns a clone.
- **Test builds only (`#[cfg(test)]`)?** No. Memoising in production too would also speed up a page that builds the same preset twice. But it would keep three warmed glaciers resident in wasm memory and add a sync primitive to the wasm bridge. So gate it to `cfg(test)`, and record that choice in a doc comment. This keeps the shipped bridge and its size budget unchanged.
- **No shorter test-only spin-up.** That would change the Grow golden command fingerprint (`GOLDEN_GROW_6FRAME_CMD_FP`, `crates/simbiguity-glaciers-wasm/src/tests.rs:399`), which the browser test shares. Correctness of the real presets is what these tests pin.
- **The opt-level override is a cheap second step, included.** Add `[profile.dev.package.simbiguity-glaciers-wasm] opt-level = 3`, following the quakes-wasm precedent, for the remaining bake and sampling work. If the size or realtime-budget gates object, drop it. The memoisation is the main fix.

## Implementation

### 1. Memoise the warmed-up preset per kind in test builds

**File**: `crates/simbiguity-glaciers-wasm/src/presets.rs`

Split the current body into a private `spin_up_preset_glacier(kind)`. Under `#[cfg(test)]`, `build_preset_glacier` reads a `static` array of three `OnceLock`s, one per `SceneKind`, fills the slot on first use, and returns `.clone()` of the cached tuple. Outside tests it calls `spin_up_preset_glacier` directly. An error result is not cached: a cached `Err` would hide the failure from later tests.

### 2. Dev profile override

**File**: `Cargo.toml`

Add `[profile.dev.package.simbiguity-glaciers-wasm]` with `opt-level = 3`, next to the existing glaciers entries.

### 3. Pin that sharing changes nothing

**File**: `crates/simbiguity-glaciers-wasm/src/tests.rs`

Add a test that builds each preset twice through `GlacierView::new` and asserts that the encoded first-frame command bytes are identical. A second test asserts that mutating one view's glacier (one `step_years`) does not change a freshly built view of the same kind. That proves the cache hands out clones, not shared state.

## Reused existing code

- `build_preset_glacier` in `crates/simbiguity-glaciers-wasm/src/presets.rs`
- `GlacierView::new` in `crates/simbiguity-glaciers-wasm/src/scene.rs`
- `Clone` derives on `Glacier` and `Heightfield`
- The `[profile.dev.package.simbiguity-quakes-wasm]` precedent in `Cargo.toml`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `preset_cache_returns_independent_clones` | 0 | — | required | byte diff between a fresh view and one built after another view was stepped |
| `wire_round_trip_encodes_identical_commands` | ≤ 120 s | — | target | under `scripts/coverage-workspace.sh` on the same host class, down from 632 s |

## Scenarios to Demonstrate

- The first test to touch a preset pays the spin-up, and later tests start at once.
- Grow, Retreat and Carve each spin up exactly once per process.
- The golden fingerprint test still passes unchanged.

Advisory, not pinned: the whole `simbiguity-glaciers-wasm` partition should run in under 5 minutes uninstrumented.