---
title: "CI runs its checks as parallel jobs on free runners, each once, with the timing suites on a runner of their own"
mode: backend
createdAt: "2026-12-19T21:51:07Z"
source: manual
---

## Summary

simbiguity's CI runs almost everything in one `rust` job on one free 4-vCPU `ubuntu-latest` runner. `scripts/check-all.sh` runs Rust tests, the site build, the Node/wasm tests and the headless-browser suites one after another on the same 4 cores, and it took about 31 minutes on PR #12. The browser suites time out when everything else is competing for the CPU. On 2026-12-19, four PR #12 runs in a row failed on a different timing or contention test each time:

- the arm64 `ocean_256_step_cost` ratio
- `browser_bench_repeatability`
- a sky-wasm test race
- `CDP Runtime.evaluate timed out after 60000ms` in `browser-bench stats`, which cancelled the WebGL2 shader parity suite

The repo is public, so standard GitHub-hosted runners are free and about 20 jobs can run at once. Split the work into parallel jobs, give the timing-sensitive suites a runner of their own, stop running the budget and convergence checks twice, and cancel runs a newer push has replaced. CI gets faster and steadier and stays free.

## Investigation

- `.github/workflows/ci.yml` (on `fast-sim-7`): job `rust` (`ubuntu-latest`) runs Repo hygiene, "Ensure Chromium for WebGL2 shader parity", "Check all" (`sh scripts/check-all.sh`), "Native C smoke test", "Real-time budgets (serial)" (`sh scripts/check-realtime-budgets.sh`) and "Reference convergence (serial)" (`sh scripts/check-reference-convergence.sh`). Job `timing-ratio-arm64` (`macos-latest`) runs `cargo run -p xtask -- timing-survey`. Job `package` runs `cargo run -p xtask -- publish --dry-run`. There is no `concurrency` group.
- `scripts/check-all.sh` itself already runs `sh scripts/check-realtime-budgets.sh` and `sh scripts/check-reference-convergence.sh`, so CI runs both twice.
- PR #12 run on `db70446c` (2026-12-19 21:20Z), `rust` job "Check all": `# tests 2943 … # pass 2925 # fail 7 # cancelled 4`, `# duration_ms 1864939`. Failures: `browser-bench stats` (`CDP Runtime.evaluate timed out after 60000ms`), "P0 WebGL2 shader parity execution and acceptance values" (`cancelledByParent`), "WebGPU ReSTIR GI acceptance benchmarks", "worker simulation offload acceptance invariants".
- simbiguity-4's fix on that PR: a shared Chromium lock for heavy browser suites on small hosts, plus longer CDP timeouts. Under `taskset -c 0-3` it measured pbr at 89.6 s and composite at 63.6 s, both over the old 60 s.
- Repo rules that read `ci.yml` and must keep passing: `repo-rules/src/realtime_budget_gate.rs` (`extract_ci_run_commands`), `repo-rules/src/reference_convergence_gate.rs`, `repo-rules/src/timing_budget_tests.rs`, and the `shadow_parity_runs_in_ci` invariant (the WebGL2 parity test must run, not skip, in CI).

## Key Decisions

- **Parallel jobs on free runners.** Split "Check all" into jobs that each get their own 4 vCPUs:
  - `lint` (fmt, clippy, docs)
  - `rust-tests` (`cargo test --workspace`, plus the `--all-features` run)
  - `site` (build-site, Node/wasm tests)
  - `browser` (Chromium/SwiftShader parity, browser-bench, the WebGPU suites)
  - `budgets` (real-time budgets and reference convergence, serial, alone on their runner)

  `check-all.sh` stays the one local command, made of named stages that CI calls one per job, so local and CI never drift.
- **Each check runs once.** Drop the duplicate budget and convergence steps.
- **Timing suites get a quiet runner.** `browser` and `budgets` run with nothing else beside them, so contention stops being a factor. Keep the lock from PR #12 as a guard for small local hosts.
- **Cancel replaced runs.** Add `concurrency: { group: ci-${{ github.ref }}, cancel-in-progress: true }`.
- **Stays free.** Only standard GitHub-hosted runners, no larger runners. Also no self-hosted runners: on a public repo, a pull request from a fork could run code on them.
- **Nightly benchmarks are out of scope.** Moving the heaviest benchmarks to a schedule is a separate product call; this plan keeps every check on every PR.

## Implementation

### 1. Named stages in check-all

**File**: `scripts/check-all.sh`

Accept an optional stage name (`lint`, `rust-tests`, `site`, `browser`, `budgets`). With none, it runs every stage in order, as today.

### 2. Parallel CI jobs

**File**: `.github/workflows/ci.yml`

Replace the single `rust` job with the five stage jobs, the existing Chromium setup in `browser` only, and `rust-cache` in each. Remove the duplicate budget and convergence steps. Add the `concurrency` group. Keep `timing-ratio-arm64` and `package` as they are, with `package` waiting on all stage jobs.

### 3. Keep the CI rules green

**File**: `repo-rules/src/realtime_budget_gate.rs`

Make sure the extracted CI run commands still find the real-time budget and reference-convergence checks, now invoked through the stage, and that `shadow_parity_runs_in_ci` still sees the parity test run in the `browser` job.

## Reused existing code

- `scripts/check-all.sh`, `scripts/check-realtime-budgets.sh`, `scripts/check-reference-convergence.sh`, `scripts/build-site.sh`
- `extract_ci_run_commands` in `repo-rules/src/realtime_budget_gate.rs`
- The Chromium setup step and Swatinem/rust-cache already in `.github/workflows/ci.yml`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ci_wall_clock_minutes` | ≤ 15 | — | advisory | PR run start to last job done, previously ~31 min for "Check all" alone |

## Scenarios to Demonstrate

- A PR run: five stage jobs in parallel, every check once, all green.
- Two quick pushes: the first run is cancelled when the second starts.
- `sh scripts/check-all.sh` with no argument locally: runs everything, as today.