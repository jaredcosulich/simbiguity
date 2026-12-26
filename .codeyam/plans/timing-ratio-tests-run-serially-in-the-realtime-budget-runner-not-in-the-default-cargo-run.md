---
title: "Timing ratio tests run serially in the realtime-budget runner, not in the default cargo run"
mode: backend
createdAt: "2026-12-26T22:39:55Z"
source: manual
---

## Summary

Timing tests fail when the host is busy, not when the code is slow. The pending proposal `wall-clock-timing-tests-flake-under-cpu-contention` records these cases:

- `browser_bench_repeatability` failed with other runners in parallel and passed under `--max-concurrent-runners 1`.
- 7 unrelated `realtime-budget` tests failed together at host load ~3.05.
- `flaky_timing_failures_in_10_loaded_runs` in `simbiguity-core` and `walk_path_p99_frame_ratio` in `xtask` are named as sites.
- On CI, run 51707661681 failed `rust-tests` on `flagship::tests::flagship_new_lazy_probes_ms_ratio` (`simbiguity-render-wasm --lib`).

Two facts cause all of these.

1. **Same-run ratio tests run in the default parallel `cargo test`.** The workspace declares 30 `SameRunRatio` timing tests in its `timing-inventory.toml` files. They are not `#[ignore]`d, so each runs beside every other test thread in its crate binary.
2. **The serialized `realtime-budget` runner is not marked timing-sensitive.** codeyam's `timingSensitive` runner flag ("runs last and alone, inside a quiet window, and is retried once on a red") is unset in `.codeyam/editor.json`. So the 52 `RealtimeBudget` tests run serially *within* their runner, while other runners load the host.

This plan moves the ratio tests out of the default run into the serialized runner, and gives every wall-clock runner the `timingSensitive` flag.

## Investigation

- **Inventory.** There are 48 `timing-inventory.toml` files (`crates/*/timing-inventory.toml`, `xtask/timing-inventory.toml`). By kind: `RealtimeBudget` 52, `SameRunRatio` 30, `PrintOnly` 3, `ClockUnitTest` 5. The schema is in `repo-rules/src/timing_inventory.rs`. `SameRunRatio` is documented there as a "Regression guard comparing against a same-run reference loop", with no isolation requirement.
- **The runner.** `scripts/check-realtime-budgets.sh` runs `cargo test --no-fail-fast $pkgs -- --ignored --test-threads=1`. `$pkgs` comes from `cargo run -q -p repo-rules --bin realtime-budget-crates`. Crate discovery is `scan_workspace_timing_tests` in `repo-rules/src/timing_budget.rs`, which matches attributes that contain both `ignore` and `realtime_budget`. `repo-rules/src/realtime_budget_gate.rs` (`command_runs_ignored_serially`) checks that CI, `scripts/check-all.sh` and `.codeyam/editor.json` all run those crates serially. The runner passes `--ignored`, so it runs *every* ignored test in a discovered crate, not just the realtime ones.
- **The CI failure** (run 51707661681, job `rust-tests`, 2026-12-25 02:39 UTC): `flagship_new_lazy_probes_ms_ratio: median ratio 0.346x exceeded 0.300x (range 0.339x..0.352x; subject 313.660 ms vs ref 907.355 ms; ratios [0.339, 0.346, 0.346, 0.348, 0.352])`. All five samples sit tightly above the limit. So on that runner the ratio really is about 0.35, which is not scatter. Isolation removes the contention variance, but it cannot fix a limit set below what a different host measures. The test is `crates/simbiguity-render-wasm/src/flagship.rs:1353` and uses `simbiguity_core::timing::measure_interleaved_ratio` and `check_ratio_budget`. The same run's `timing-ratio-arm64` job (`cargo run -p xtask -- timing-survey`) failed `house_scene::tests::luminaire_house_encode_cost_ratio` (`crates/simbiguity-house-wasm/src/house_scene.rs:678`).
- **The codeyam flag exists and is unused.** codeyam-editor's `TestRunnerConfig` has `timing_sensitive` (JSON `timingSensitive`). `grep -n timingSensitive .codeyam/editor.json` returns nothing.
- **Already isolated:** `browser_bench_repeatability` (`xtask/src/browser_bench_tests.rs:246`, `#[ignore = "xtask_browser"]`, runner `scripts/check-xtask-browser.sh`) and `walk_path_p99_frame_ratio` (`xtask/src/walk_path.rs:175`, `#[ignore = "xtask_perf"]`, runner `scripts/check-xtask-perf.sh`). They run serially inside their own runners but still beside other runners. `scripts/browser-bench/chromium-lock.js` serializes Chromium processes only, not cargo.
- **Overlap with queued plans.** `ci-timing-ratios-that-survive-runner-noise-and-a-timeout-on-every-job` rewrites the estimators of two JS-side ratios (`photo_mode_idle_cost_while_moving`, `flagship_main_thread_executor_ms_ratio` in `site/integration/*.test.js`) and adds CI job timeouts. This plan touches neither those files nor `ci.yml` timeouts. It changes where Rust ratio tests run, and the local runner flags.

## Key Decisions

- **One new ignore tag, `same_run_ratio`, run by the existing serialized runner.** Every `SameRunRatio` inventory entry gets `#[ignore = "same_run_ratio"]`. `scan_workspace_timing_tests` treats `realtime_budget` and `same_run_ratio` as serial-only, so the crate lands in `realtime-budget-crates`, and the runner's `--ignored --test-threads=1` picks the test up. No new runner or script is needed. Reusing `realtime_budget` would mislabel ratios as absolute budgets in the inventory.
- **A repo rule keeps it that way.** A `repo-rules` test fails when an inventory `SameRunRatio` or `RealtimeBudget` entry's test is not ignored with its matching tag. It fails the other way too, when a test that calls `check_ratio_budget` or `measure_interleaved_ratio` is missing from the inventory. `ClockUnitTest` entries, the helper's own unit tests, stay in the default run.
- **`timingSensitive: true` on every wall-clock runner.** That means `realtime-budget`, `xtask-perf`, `xtask-browser`, and the `node-browser` runner or partition's runner if browser-bench repeatability lives there. Set it through `codeyam-editor editor config-override` / the config commands, and check with `config-query --runners`. This is the cross-runner serialization the proposal asked for. codeyam already implements it, so no lock-file protocol is needed in the repo.
- **`flagship_new_lazy_probes_ms_ratio`'s limit is a measured question, not a guess.** After the move, record its serial median on the two host classes we have (the CI x86 runner and a fleet VM). If the serial CI median still exceeds 0.30, follow the acceptance-value policy and report it: it is a `target`, and the build must not silently loosen it. Lazy construction measuring 35% of eager on that host may be a real cost in the lazy path.
- **CI keeps running them.** `scripts/check-all.sh` already runs `check-realtime-budgets.sh` after the workspace test. The `realtime_budget_gate` assertion that CI runs every discovered crate serially carries over automatically once the scan includes the new tag.

## Implementation

### 1. Scan both serial tags

**File**: `repo-rules/src/timing_budget.rs`

In `scan_workspace_timing_tests`, recognise `ignore = "same_run_ratio"` alongside `realtime_budget`, and record which tag each test carries. `realtime_budget_crates` (`repo-rules/src/realtime_budget_crates.rs`) then includes crates that have either tag.

### 2. Tag the 30 ratio tests

**Files**: each test named by a `kind = "SameRunRatio"` entry in `crates/*/timing-inventory.toml` / `xtask/timing-inventory.toml`. That includes `crates/simbiguity-render-wasm/src/flagship.rs`, `crates/simbiguity-render-wasm/src/weather_coupling.rs`, `crates/simbiguity-house-wasm/src/house_scene.rs` and `crates/simbiguity-render/src/frame.rs`.

Add `#[ignore = "same_run_ratio"]` under each `#[test]`. Enumerate the tests from the inventory files, not by grep. Leave the `cfg!(not(coverage))` enforcement as it is.

### 3. Inventory/attribute agreement rule

**File**: `repo-rules/src/timing_budget_tests.rs`

Add `same_run_ratio_tests_are_ignored_for_the_serial_runner` and `ratio_helpers_are_only_called_from_inventoried_tests`.

### 4. Mark the wall-clock runners timing-sensitive

**File**: `.codeyam/editor.json`

Set `timingSensitive: true` on `realtime-budget`, `xtask-perf` and `xtask-browser`, plus the runner that executes `site/integration/browser-bench.test.js`.

## Reused existing code

- `scan_workspace_timing_tests` and `ScannedTimingTest` in `repo-rules/src/timing_budget.rs`
- `realtime_budget_crates` in `repo-rules/src/realtime_budget_crates.rs`
- `command_runs_ignored_serially` in `repo-rules/src/realtime_budget_gate.rs`
- `TimingKind` and the inventory loader in `repo-rules/src/timing_inventory.rs`
- `measure_interleaved_ratio` and `check_ratio_budget` in `crates/simbiguity-core/src/timing.rs`
- `scripts/check-realtime-budgets.sh`, unchanged

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `same_run_ratio_tests_are_ignored_for_the_serial_runner` | 0 | — | required | inventory ratio tests left in the default run |
| `ratio_helpers_are_only_called_from_inventoried_tests` | 0 | — | required | uninventoried callers |
| `flagship_new_lazy_probes_ms_ratio` | ≤ 0.3 | — | target | serial median, reported per host |

## Scenarios to Demonstrate

- `cargo test -p simbiguity-render-wasm --lib` no longer runs any ratio test.
- `sh scripts/check-realtime-budgets.sh flagship_new_lazy_probes_ms_ratio` runs it serially.
- A refresh with several runners shows the timing-sensitive runners starting after the others finish.

## Source

Promoted from pending proposal `wall-clock-timing-tests-flake-under-cpu-contention` (evidence fnd-c13cdc9dd733, fnd-400963551779, fnd-14615165677c and four more), extended with CI run 51707661681.