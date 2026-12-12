# Real-Time Budget 10-Run Measurement Proof

Measured on Linux x86_64 (`4` vCPUs, Intel Xeon 2.20 GHz, Rust `1.99.0`, debug test profile) on `2026-12-12`.

## Methodology

- **Runs 1–5 (`parallel`)**: Ran every workspace timing-bearing crate (`repo-rules`, `simbiguity-core`, `simbiguity-flocks`, `simbiguity-house-wasm`, `simbiguity-physics` timing + non-60s tests, `simbiguity-render`, `simbiguity-render-wasm`, `simbiguity-terrain`, `simbiguity-texture`, `simbiguity-waves`, plus `xtask`'s `walk_path` and `cpu_clock` tests) in parallel, immediately followed by the serial real-time budget gate `sh scripts/check-realtime-budgets.sh --show-output` (`--ignored --test-threads=1`).
- **Runs 6–10 (`loaded`)**: Ran the same parallel test suite concurrently alongside `sh scripts/build-site.sh` (compiling scalar + SIMD WASM bridges and running `scripts/check-budgets.sh` on the other cores), waited for both to finish, and immediately ran `sh scripts/check-realtime-budgets.sh --show-output` serially.
- **Additional full-workspace runs**: Two full 60-crate `cargo test --workspace --no-fail-fast` runs (including `xtask`'s 355s path-tracer and SIMD suites) were also executed before the 10-run timing sweep, each followed by `sh scripts/check-realtime-budgets.sh --show-output`; both serial runs passed 6/6.

To capture per-frame milliseconds from the six `#[ignore = "realtime_budget"]` tests without altering the timed sections or leaving production edits behind, a temporary `std::println!` was placed after each test's `start.elapsed()` computation during measurement and reverted immediately afterward. No budget threshold was loosened.

## Per-Run Outcomes (10-Run Sweep)

| Run | Mode | Engine Timing Guards | Serial `realtime_budget` (6/6) | Notes |
|---|---|---|---|---|
| Run 1 | parallel | PASS | PASS | All 16 parallel timing tests + 6/6 serial budgets passed |
| Run 2 | parallel | PASS | PASS | All 16 parallel timing tests + 6/6 serial budgets passed |
| Run 3 | parallel | PASS | PASS | All 16 parallel timing tests + 6/6 serial budgets passed |
| Run 4 | parallel | PASS | PASS | All 10 engine ratio/realtime guards + 6/6 serial budgets passed; pre-existing synthetic self-test `simbiguity_core::timing::tests::flaky_timing_failures_in_10_loaded_runs` failed 1/10 internal sub-runs under 9-thread contention on 4 cores (see Disclosed Pre-Existing Flakes below) |
| Run 5 | parallel | PASS | PASS | All 16 parallel timing tests + 6/6 serial budgets passed |
| Run 6 | loaded | PASS | PASS | Concurrent `sh scripts/build-site.sh` exited 0; all 16 timing tests + 6/6 serial budgets passed |
| Run 7 | loaded | PASS | PASS | All 16 timing tests + 6/6 serial budgets passed; background `build-site.sh` load job hit `check-bench` contention (`mesh_32_transient_100_steps` exceeded 23000 us while competing with tests) |
| Run 8 | loaded | PASS | PASS | Concurrent `sh scripts/build-site.sh` exited 0; all 16 timing tests + 6/6 serial budgets passed |
| Run 9 | loaded | PASS | PASS | Concurrent `sh scripts/build-site.sh` exited 0; all 16 timing tests + 6/6 serial budgets passed |
| Run 10 | loaded | PASS | PASS | All 16 timing tests + 6/6 serial budgets passed; background `build-site.sh` load job hit `check-bench` contention (`mesh_32_transient_100_steps` exceeded 23000 us while competing with tests) |

**Pass counts:**
- Serial `realtime_budget` step (`sh scripts/check-realtime-budgets.sh`): **10/10 PASS** (0 failures; **12/12 PASS** including the 2 full 60-crate runs).
- Parallel timing suite (Runs 1–5): **4/5 PASS** across all tests (**5/5 PASS** for all engine ratio guards; 1 flake in synthetic `simbiguity-core` self-test in Run 4).
- Loaded timing suite alongside `sh scripts/build-site.sh` (Runs 6–10): **5/5 PASS** for the test suite (`suite=0` in all 5 loaded runs).

## Worst Measured Value of Each Real-Time Budget

Values below are the worst (maximum) per-frame / per-step times observed across the 10-run sweep (with the higher of the 10-run sweep and the 2 initial full-workspace runs noted in the last column). All six stayed strictly inside their unloosened limits.

| Test | Worst (10-run sweep) | Unloosened Budget | Min (10-run sweep) | Worst incl. 2 full-workspace runs |
|---|---|---|---|---|
| `flagship_room_frame_time` | 0.409 ms | <= 16.7 ms | 0.263 ms | 0.477 ms |
| `flagship_room_frame_time_with_new_props` | 0.328 ms | <= 16.7 ms | 0.266 ms | 0.575 ms |
| `gi_frame_cost` | 2.920 ms | < 250.0 ms | 2.659 ms | 8.969 ms |
| `ten_room_house_frame_time` | 0.543 ms | <= 10.0 ms | 0.346 ms | 0.543 ms |
| `realistic_house_frame_time` | 0.562 ms | <= 16.7 ms | 0.348 ms | 0.562 ms |
| `photo_step_respects_time_budget` | 8.159 ms | <= 16.0 ms | 8.012 ms | 8.165 ms |

## Disclosed Pre-Existing Flakes Observed During Measurement

1. **`simbiguity_core::timing::tests::flaky_timing_failures_in_10_loaded_runs`** (Run 4 of the 10-run sweep): failed 1 of its 10 internal sub-runs (`expected 0 flaky timing failures across 5 parallel + 5 loaded runs, got 1`). That synthetic self-test spawns 5 concurrent test threads + 4 spinner threads (9 threads on 4 cores) measuring 0.4 ms wall-clock `Instant::now()` loops over 7 rounds. Not altered in this cycle because `simbiguity-core` is `#![forbid(unsafe_code)]` and outside this plan's scope.
2. **`xtask::walk_path::tests::walk_path_p99_frame_ratio`** (initial full-workspace Run 1 only): measured `p99 / median = 3.563 > 1.5` during the cold workspace build; subsequently passed in full-workspace Run 2, 5/5 standalone runs, 5/5 runs under `build-site.sh` load, and 10/10 runs of the 10-run sweep.
3. **`scripts/check-budgets.sh` (`check-bench`) under concurrent load** (background `sh scripts/build-site.sh` in Runs 7 & 10): `mesh_32_transient_100_steps` exceeded its 23,000 us wall-clock microbenchmark budget while competing with the parallel test suite (it exited 0 in Runs 6, 8, and 9 and passes when run alone).
