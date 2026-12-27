---
title: "perf -- Steady demo animation: the walk-path stutter budget covers every physics demo, and the gallery reports new hitches"
mode: backend
createdAt: "2026-12-27T18:43:58Z"
prefix: "perf"
source: manual
dependsOn: ["gpu-simulation-parity-tests-finish-under-load-hold-the-chromium-lock-and-skip-unasserted-software-benchmarks"]
---

## Summary

Demo animations should stay steady, and the only check that can fail on a stutter today covers one scene. `walk_path_p99_frame_ratio` (`xtask/src/walk_path.rs`) walks the Smoothness scene and fails when the slowest frame in a hundred costs more than 1.5 typical frames. Every other demo has no stutter check that can go red. The real-GPU gallery sweep records per-demo frame intervals, but only as an advisory. And two hardware frame-time tests check their budget only when `adapter.software` is false, so on CI's software GPU they pass without checking anything. This plan does three things. It extends the deterministic walk budget from one scene to every `simbiguity-physics-view` demo, Mechanisms (the new clockwork bench) included. It records a stutter figure for each demo in the gallery report, so a regression is visible in the PR comment. And it makes the software-adapter guard scan catch `.software` checks as well as `isFallbackAdapter` ones. This closes the open "4. Budgets" item from `smoothness-interpolated-fixed-steps-temporal-anti-aliasing-frame-pacing-and-enforced-budgets` (proposal `finish-budgets-from-smoothness-interpolated-fixed-steps-temporal-anti-aliasing-frame-pacing-an`, flagged as only partly done at `xtask/src/walk_path.rs:33`).

## Investigation

- **The one enforced budget.** `xtask/src/walk_path.rs` measures the CPU cost of each frame (fixed physics steps plus `encode(2560, 1440)`) over a 600-frame walk of `Smooth`. Each frame's cost is the least of several walks (`merge_walks_until_settled`, up to `MAX_SETTLE_ROUNDS` extra rounds). It asserts `p99_ratio(&costs) <= P99_RATIO_BUDGET` (1.5). CPU time and the minimum across walks make it hold on any machine. It is `#[ignore = "xtask_perf"]`, inventoried in `xtask/timing-inventory.toml`, run by `scripts/check-xtask-perf.sh`, and that runs in CI's `rust-tests` job through `scripts/check-all.sh` (`run_rust_tests`).
- **The same scene API across physics-view.** `Smooth` (`smooth.rs`), `Mechanisms` (`mechanisms.rs`), `Breakage` (`breakage.rs`), `GranularDemo` (`granular.rs`), `SoftBodies` (`softbody.rs`) and `Hands` (`hands.rs`) in `crates/simbiguity-physics-view/src/` all expose `new() -> Result<_, PhysicsError>`, `frame(&mut self, real_dt: f64)` and `encode(&mut self, width, height) -> &[u32]`. `xtask/Cargo.toml` already depends on `simbiguity-physics-view`. Only `frame`'s return type differs (`GranularDemo` returns `usize`, the others `u32`).
- **The gallery sweep cannot enforce milliseconds on CI's hardware.** `scripts/browser-bench/demo-health.js` records rAF intervals while it drives each demo for 3 s and reports `interactionP50Ms`/`P95Ms`/`P99Ms`/`MaxMs`. `scripts/browser-bench/demo-health-metrics.js` marks a demo `advisory` above `interactionP95AdvisoryMs: 33` and never fails on timing. `scripts/browser-bench/pr-gallery-compare.js` labels a row `slower` at a p95 ratio of 1.5 or more (and at least 4 ms more) against main's gallery, but `pr-gallery.js` exits non-zero only when the gallery fails to build.
- **Evidence from the `gpu-gallery` artifacts** (downloaded 2026-12-27 from runs 51813331576 `main` @66f76f22, 51797258697 @fc5460af, 51840034503 @ac49b9ea and 51773876717 @1cfc06c0). The runner is `macos-latest`, `ANGLE Metal Renderer: Apple Paravirtual device`, mode `webgl-only` (no WebGPU adapter).
  - All 79 demos are `advisory` in every run. p50 intervals sit on vsync multiples (16.67, 33.33, 50, 66.66 ms) and 3 s gives only 35–144 samples, so p99 is close to the max.
  - Run-to-run noise for identical demos is large. Comparing per-demo p95 between main and each of the other three runs gives ratios from 0.47 to 2.0. Between 1 and 6 demos cross the existing 1.5× `slower` line with no relevant code change. Single demos swing widely: circuit-3d p99 is 583 / 400 / 117 / 450 ms, and flagship-room p99 is 100 / 67 / 817 / 83 ms.
  - Some demos hitch in every run: sandbox (p99 2083–2283 ms) and materials (p99 533–750 ms).
- **Hardware budgets that pass unchecked on software.** `site/integration/demo-health.test.js`, `gaits_interaction_frame_ms_p95`, asserts `<= 16.7` only inside `if (!report.adapter.software)`. `site/integration/gpu-sim-parity.test.js` does the same in `gpu_ocean_1024_step_cost`, `gpu_smoke3d_128_step_ms` and `fluids_gpu_frame_ms_p95` (`if (!bench.software ...)`). The guard added by `gpu-budget-tests-skip-on-a-software-adapter-instead-of-passing-unchecked` (`site/js/hardware-budget-guards.test.js`) only matches `isFallbackAdapter`, so it misses all four. The gpu-sim-parity three belong to the sibling plan `gpu-simulation-parity-tests-finish-under-load-hold-the-chromium-lock-and-skip-unasserted-software-benchmarks`. This plan depends on that one.

## Key Decisions

- **The enforced budget stays deterministic CPU time, not browser wall time.** The artifact evidence shows that browser intervals on the paravirtual runner vary up to 2× between runs of the same code. Any wall-clock gate there would fail random PRs. The walk-path method (CPU stopwatch, minimum over walks, a p99/median ratio) already holds on any host, so it is the one this plan extends.
- **One walk table, not one copy per scene.** Make the walk generic over a small `WalkScene` trait in `xtask/src/walk_path.rs` (`new`, `frame(dt)`, `encode(w, h)`). Each scene gets its own `#[test]` that reuses `frame_costs` and `merge_walks_until_settled` unchanged. Each test is named in the timing inventory as `RealtimeBudget`-style ignored `xtask_perf` work, the same as `walk_path_p99_frame_ratio`.
- **The 1.5 budget is shared, and per-scene exceptions need measured evidence.** Every scene starts at `P99_RATIO_BUDGET`. A scene whose serial p99/median exceeds 1.5 on two hosts (this machine and a fleet VM) is a real stutter to report in the journal and fix. Loosen it only when a per-frame cost is periodic by design (for example a clockwork escapement whose tick does more work). In that case the test's `//` comment names the cause and the measured ratio, and the budget for that one scene goes no higher than the measured value plus 10%.
- **The gallery gets a stutter figure, reported but not gating.** Add `hitchRatio = interactionP99Ms / interactionP50Ms` and `longFrameCount` (intervals above 2× the median) per demo. Add a `stutter` row status when the PR's hitch ratio is at least 2× main's *and* its long-frame count rose. The PR comment then names a new hitch, but the job does not fail, because the evidence above says it cannot do so honestly. The status is labeled as "diagnostic" whenever `gpuMode` is not `hardware`, matching how `diagnosticTiming` already works.
- **Hardware frame budgets skip on software and never pass silently.** Split `gaits_interaction_frame_ms_p95` the same way the completed plan split its tests. The functional checks keep the name, and `gaits_interaction_frame_ms_p95_hardware_budget` calls `requireHardwareAdapter` (`site/integration/hardware-adapter.js`). Extend the guard scanner to treat a negated `.software` condition guarding an `assert` with no `t.skip` the same as `isFallbackAdapter`.
- **Out of scope:** the sandbox and materials hitches themselves. The new per-scene budgets and the gallery stutter figure will name them. Fixing a specific demo's stutter is a follow-up per demo.

## Implementation

### 1. Generic walk over every physics-view scene

**File**: `xtask/src/walk_path.rs`

Introduce `WalkScene` and implement it for `Smooth`, `Mechanisms`, `Breakage`, `GranularDemo`, `SoftBodies` and `Hands`. Make `frame_costs` generic over the scene. Keep `quantile`, `p99_ratio`, `merge_walks_until_settled` and their existing tests as they are. Add one ignored `xtask_perf` test per new scene (`mechanisms_walk_p99_frame_ratio`, `breakage_walk_p99_frame_ratio`, `granular_walk_p99_frame_ratio`, `softbody_walk_p99_frame_ratio`, `hands_walk_p99_frame_ratio`). Each takes `one_heavy_test_at_a_time` and asserts `p99_ratio <= P99_RATIO_BUDGET`. Confirm at build time that each scene animates without input during the walk. A scene that sits still measures nothing useful, so drive it with its existing scripted motion, if it has one, before timing. If the file grows past ~300 lines, move the scene impls to `xtask/src/walk_path_scenes.rs` (new).

### 2. Inventory the new timing tests

**File**: `xtask/timing-inventory.toml`

Add one entry per new test, with the same kind and notes as `walk_path_p99_frame_ratio`. The queued plan `timing-ratio-tests-run-serially-in-the-realtime-budget-runner-not-in-the-default-cargo-run` adds an inventory/attribute agreement rule. These entries must satisfy it.

### 3. Stutter figure in the health report and the PR comparison

**File**: `scripts/browser-bench/demo-health-metrics.js`

In `normalizeDemoEntry`, compute `hitchRatio` and `longFrameCount` from the recorded intervals (pass the long-frame count through from `demo-health.js`, which has the raw intervals). Add both to the summary, as `worstHitchRatio` and its slug.

**File**: `scripts/browser-bench/pr-gallery-compare.js`

Add a `stutter` status to `classifyRowStatus` and `STATUS_SORT_ORDER`, using the thresholds above in `GALLERY_THRESHOLDS`, and count it in the summary counts. Show the before/after hitch ratio in the row.

**File**: `scripts/browser-bench/demo-health.js`

Return `longFrameCount` from the interval samples beside the existing p50/p95/p99.

### 4. Split the gaits hardware budget and widen the guard

**File**: `site/integration/demo-health.test.js`

Move the `<= 16.7` assertion out of `gaits_interaction_frame_ms_p95` into `gaits_interaction_frame_ms_p95_hardware_budget`. Cache the sweep result between the two so the browser runs once.

**File**: `site/js/hardware-budget-guards.test.js`

Make the scanner also flag negated `.software` conditions (`!x.software`, `x.software === false`) that guard an `assert` with no `t.skip` or `requireHardwareAdapter`. Add positive and negative fixture strings. Its zero-offender assertion must stay green after step 4 and the sibling plan.

## Reused existing code

- `frame_costs`, `merge_walks_until_settled`, `p99_ratio`, `quantile` and `P99_RATIO_BUDGET` in `xtask/src/walk_path.rs`
- `CpuStopwatch` and `prefer_performance_cores` in `xtask/src/cpu_clock.rs`
- `one_heavy_test_at_a_time` in `xtask/src/test_support.rs`
- `Smooth` in `crates/simbiguity-physics-view/src/smooth.rs`, `Mechanisms` in `crates/simbiguity-physics-view/src/mechanisms.rs`, `Breakage` in `crates/simbiguity-physics-view/src/breakage.rs`, `GranularDemo` in `crates/simbiguity-physics-view/src/granular.rs`, `SoftBodies` in `crates/simbiguity-physics-view/src/softbody.rs`, `Hands` in `crates/simbiguity-physics-view/src/hands.rs`
- `requireHardwareAdapter` in `site/integration/hardware-adapter.js`
- `compareHealth`, `classifyRowStatus` and `GALLERY_THRESHOLDS` in `scripts/browser-bench/pr-gallery-compare.js`
- `DEMO_HEALTH_THRESHOLDS` and `normalizeDemoEntry` in `scripts/browser-bench/demo-health-metrics.js`
- No per-demo stutter metric exists today. Survey of `scripts/browser-bench/` and `site/js/frame-pacer.js`: the pacer publishes p50/p95/p99 intervals, but nothing compares p99 with the median or counts long frames.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `walk_path_p99_frame_ratio` | ≤ 1.5 | — | target | unchanged, Smoothness scene |
| `mechanisms_walk_p99_frame_ratio` | ≤ 1.5 | — | target | clockwork bench; exception rule in Key Decisions |
| `breakage_walk_p99_frame_ratio` | ≤ 1.5 | — | target | |
| `granular_walk_p99_frame_ratio` | ≤ 1.5 | — | target | |
| `softbody_walk_p99_frame_ratio` | ≤ 1.5 | — | target | |
| `hands_walk_p99_frame_ratio` | ≤ 1.5 | — | target | |
| `no_silent_hardware_budget_guards` | 0 | — | required | offenders, now including `.software` guards |

## Scenarios to Demonstrate

- `sh scripts/check-xtask-perf.sh walk_p99_frame_ratio` runs all six walk budgets and prints each p99/median.
- A scene slowed on purpose every 50th frame (local only, not committed) fails its walk budget, which proves the check catches a real hitch.
- A PR gallery comment shows a `stutter` row for a demo whose hitch ratio doubled, and shows no `stutter` rows when the gallery is compared with main for an unchanged commit.
- On SwiftShader, `gaits_interaction_frame_ms_p95_hardware_budget` reports skipped, not passed.