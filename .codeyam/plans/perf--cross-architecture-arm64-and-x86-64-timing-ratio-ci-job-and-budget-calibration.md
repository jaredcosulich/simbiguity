---
title: "perf -- Cross-architecture ARM64 and x86_64 timing-ratio CI job and budget calibration"
mode: backend
createdAt: "2026-12-15T11:34:44Z"
prefix: "perf"
source: manual
---

## Summary

Commit `c7c0b64f` delivered `throughput_reference_work_loop` and tightened `marble_512_generation_time` on x86_64, but left 4 of 7 deliverables `not-delivered` because no Apple silicon (ARM64) machine was available on the Linux build container. Meanwhile, `crates/simbiguity-core/src/timing.rs` already documents a 25.6% cross-architecture gap on `erode_512_by_1000_steps_time` (`2.15×` x86_64 vs `2.7×` Mac — above the 15% portability goal), and four other ratio tests have unbalanced subject/reference durations or budgets 7×–91× above their measured medians. This plan adds an `xtask timing-survey` diagnostic command, fixes the documented gapped and unbalanced ratio tests, and adds an ARM64 CI job (`macos-14`) to `.github/workflows/ci.yml` so every PR verifies the same-run timing-ratio suite on both ARM64 and x86_64.

## Key Decisions

- **Make cross-architecture verification automated in CI rather than manual on a laptop.** Add a `timing-ratio-arm64` job on `macos-14` in `.github/workflows/ci.yml` that runs all workspace `measure_interleaved_ratio` tests (and prints their medians via `xtask timing-survey`), so ARM64 regressions and cross-arch drift are caught automatically on every PR.
- **Fix the already-evidenced gapped and unbalanced tests now.** The survey table in `crates/simbiguity-core/src/timing.rs:26-36` already identifies:
  - `erode_512_by_1000_steps_time` (`crates/simbiguity-terrain/tests/acceptance.rs:289`): `2.15×` x86_64 vs `2.7×` Mac (25.6% gap) using scalar `reference_work_loop` — switch to `throughput_reference_work_loop` and rebalance `REF_ITERS` so reference time is 25–100% of subject time.
  - `hundred_sleeping_bodies_step_time` (`crates/simbiguity-physics/src/contact_tests.rs:283`): `0.08 ms / 0.57 ms` (`0.15×` vs `10.0×` budget — 67× headroom, subject 7× shorter than reference). Batch iterations so subject time is ≥ 2 ms, size reference to 25–100% of subject time, and tighten the budget.
  - `dof_and_blur_cost_1080p` (`crates/simbiguity-render/src/pipeline.rs:1876`): `0.15 ms / 1.41 ms` (`0.11×` vs `10.0×` budget — 91× headroom, subject 9× shorter than reference). Rebalance reference and tighten the budget.
  - `rubber_ball_1000_tets_frame_cost` (`crates/simbiguity-physics/src/softbody_tests.rs:424`): `2.53×` vs `25.0×` budget (10× headroom) and `ten_thousand_instances_encode_cost` (`crates/simbiguity-render/src/frame.rs:2934`): `1.77×` vs `12.0×` budget (6.8× headroom) — rebalance to ≥ 5 rounds with 25–100% ref/subject ratio and tighten budgets to ~2.5×–3.0× baseline (leaving safe cross-arch margin until `macos-14` CI reports exact ARM64 medians).
- **Document both-arch survey format in `xtask timing-survey`.** Provide a repeatable command that runs all 9 ratio tests with `--nocapture` and formats a clean Markdown table of `(test, reference, rounds, subject_ms, ref_ms, median_ratio, budget)` for updating `crates/simbiguity-core/src/timing.rs` doc comments after the first `macos-14` CI run.

## Investigation

Existing x86_64 survey recorded at `crates/simbiguity-core/src/timing.rs:26-36`:
- `erode_512_by_1000_steps_time`: `2.15×` x86_64 (`60 ms / 28 ms`) vs `~2.7×` Mac — 25.6% cross-arch spread using `reference_work_loop(10_000_000)`.
- `hundred_sleeping_bodies_step_time`: `0.15×` (`0.08 ms / 0.57 ms`), budget `10.0×`.
- `dof_and_blur_cost_1080p`: `0.11×` (`0.15 ms / 1.41 ms`), budget `10.0×`.
- `rubber_ball_1000_tets_frame_cost`: `2.53×` (`14 ms / 5.6 ms`), budget `25.0×`.
- `ten_thousand_instances_encode_cost`: `1.77×` (`5.0 ms / 2.8 ms`), budget `12.0×`.
- `.github/workflows/ci.yml` currently runs only on `ubuntu-latest` (x86_64), so ARM64 regressions are never tested in CI.

## Implementation

### 1. Re-point and rebalance the gapped and bloated ratio tests

**File**: `crates/simbiguity-terrain/tests/acceptance.rs`

Switch `erode_512_by_1000_steps_time` from `reference_work_loop` to `throughput_reference_work_loop` sized to 25–100% of subject duration over ≥ 5 rounds, and tighten its budget from `6.5` based on the measured ratio.

**File**: `crates/simbiguity-physics/src/contact_tests.rs`

Rebalance `hundred_sleeping_bodies_step_time` (batch inner steps so subject duration is ≥ 2 ms and reference duration is 25–100% of subject) and tighten its budget from `10.0`.

**File**: `crates/simbiguity-render/src/pipeline.rs`

Rebalance `dof_and_blur_cost_1080p` so reference duration is 25–100% of subject duration over ≥ 5 rounds and tighten its budget from `10.0`.

**File**: `crates/simbiguity-physics/src/softbody_tests.rs`

Rebalance `rubber_ball_1000_tets_frame_cost` and tighten its budget from `25.0`.

**File**: `crates/simbiguity-render/src/frame.rs`

Rebalance `ten_thousand_instances_encode_cost` and tighten its budget from `12.0`.

**File**: `crates/simbiguity-core/src/timing.rs`

Update the survey table in the module doc comment with the recalibrated reference workloads, measured x86_64 medians, and tightened budgets.

### 2. Add `xtask timing-survey` diagnostic subcommand

**New file**: `xtask/src/timing_survey.rs`

Run the inventoried `SameRunRatio` tests with `--nocapture`, parse or print each `RatioMeasurement` line (adding a brief `eprintln!` diagnostic line gated on an env var such as `SIMBIGUITY_PRINT_TIMING=1` in `check_ratio_budget` so normal test output stays quiet), and emit a Markdown table with host architecture (`std::env::consts::ARCH`).

**File**: `xtask/src/main.rs`

Wire `"timing-survey"` to `timing_survey::run(&repo_root())`.

### 3. Add an ARM64 timing-ratio verification job to CI

**File**: `.github/workflows/ci.yml`

Add a `timing-ratio-arm64` job running on `macos-14` (Apple silicon) that installs the Rust toolchain and runs `SIMBIGUITY_PRINT_TIMING=1 cargo run -p xtask -- timing-survey`, failing if any of the 9 same-run ratio tests exceed budget on ARM64 and printing the ARM64 baseline table in the job log.

## Reused existing code

- `measure_interleaved_ratio`, `check_ratio_budget`, `reference_work_loop`, `throughput_reference_work_loop`, `RatioMeasurement` from `crates/simbiguity-core/src/timing.rs` (glossary entries: `measure_interleaved_ratio`, `throughput_reference_work_loop`)
- `TIMING_TEST_INVENTORY` and timing-inventory loader from `repo-rules/src/timing_budget.rs` (migrated to per-crate inventory files on `origin/fast-sim-6`)
- Existing-implementation survey: `.github/workflows/ci.yml` currently has no ARM64 / `macos-14` job, and `xtask/src/main.rs` has no `timing-survey` subcommand.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `erode_512_by_1000_steps_time` | ≤ 4.0 | — | target | tightened ratio budget after switching to `throughput_reference_work_loop` |
| `hundred_sleeping_bodies_step_time` | ≤ 3.5 | — | target | tightened from 10.0× after rebalancing ref/subject durations |
| `dof_and_blur_cost_1080p` | ≤ 3.5 | — | target | tightened from 10.0× after rebalancing ref/subject durations |
| `rubber_ball_1000_tets_frame_cost` | ≤ 6.0 | — | target | tightened from 25.0× |
| `ten_thousand_instances_encode_cost` | ≤ 4.5 | — | target | tightened from 12.0× |

## Scenarios to Demonstrate

- Running `SIMBIGUITY_PRINT_TIMING=1 cargo run -p xtask -- timing-survey` executes all 9 same-run ratio tests green under full parallelism and prints a clean Markdown table with architecture and median ratios.
- Every ratio test's median reference duration sits within 25–100% of its subject duration over ≥ 5 rounds.
- `.github/workflows/ci.yml` defines a valid `macos-14` `timing-ratio-arm64` job that runs the ratio suite on Apple silicon.