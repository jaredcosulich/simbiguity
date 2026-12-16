---
title: "perf -- Timing-ratio tests that hold on both ARM and x86"
mode: backend
createdAt: "2026-12-14T11:31:17Z"
prefix: "perf"
source: manual
---

## Summary

The timing-ratio regression tests (`simbiguity_core::timing`) were meant to work on any machine: time the code under test against a fixed reference loop in the same run, and check the ratio. In practice the ratio depends on the CPU. `marble_512_generation_time` measures about 48× on Apple silicon and about 85× on GitHub's x86_64 runner. Its 80× budget was calibrated on a Mac, so it failed CI in 2 of 4 runs and was raised to 135× as a stopgap on fast-sim-5. That makes it far less sensitive on the Mac, where a 2.8× slowdown would now pass. This plan makes the ratios hold across ARM and x86, reduces contention noise, then tightens marble and any other test with the same problem back to an honest budget.

## Key Decisions

- **Fix the measurement, not the numbers.** Raising budgets per architecture (or keeping per-arch constants) hides the problem. The reference work should scale like the subject across ISAs.
- **The reference should look like the work.** `reference_work_loop` is a single latency-bound scalar dependency chain: an LCG plus one f64 accumulator. Marble's bake is throughput-bound noise math (F64x2 SIMD in `simbiguity-math` at opt-level 3, called from `simbiguity-texture` at opt-level 0). The two scale differently across Apple and x86 cores. Two options to evaluate at execution:
  - (a) A small family of references, such as `reference_work_loop` (scalar latency) and a new throughput/SIMD-style reference built on `simbiguity_math::F64x2` and hash/noise-like float ops. Each test picks the closest match.
  - (b) One mixed reference.

  Choose by measured cross-arch spread, not by taste.
- **Comparable durations and more rounds.** A 1.4 s subject against a 16 ms reference means parallel `cargo test` contention lands on the subject far more often. Size each test's reference to roughly 25–100% of its subject's time, and use at least 5 rounds (the median is already used).
- **Calibrate on both architectures.** Record measured ratios on Apple silicon and on the x86_64 CI runner for every ratio test, in the test's doc comment or `docs/`. Set each budget at about 1.5× the larger of the two. A test is portable when its two baselines differ by ≤ 15%.

## Implementation

### 1. Add an architecture-tracking reference workload

**File**: `crates/simbiguity-core/src/timing.rs`

Keep `reference_work_loop` for the scalar tests. Add a throughput-oriented reference (independent lanes, f64 mul/add and floor/fract style ops as in value noise), or a parameterised mix. It must be `#[inline(always)]`, deterministic and dependency-free, matching the existing style. `simbiguity-core` cannot depend on `simbiguity-math` if layering forbids it (check `repo-rules/src/architecture_tests.rs`); if so, write plain f64 lane arithmetic. Unit-test it the way `reference_work_loop_is_deterministic_and_finite` does.

### 2. Measure every ratio test on both architectures

Survey all callers of `measure_interleaved_ratio`:
- `crates/simbiguity-texture/src/stone.rs` (marble 135×, stopgap)
- `crates/simbiguity-physics/src/softbody_tests.rs` (25×)
- `crates/simbiguity-physics/src/contact_tests.rs` (10×)
- `crates/simbiguity-render/src/pipeline.rs` (10×)
- `crates/simbiguity-render/src/frame.rs` (12×)
- `crates/simbiguity-render/src/probes.rs`
- `crates/simbiguity-terrain/tests/acceptance.rs` (6.5×)
- `crates/simbiguity-flocks/src/tests.rs` (4×)
- `crates/simbiguity-waves/src/cascades.rs` (4×)

For each, record the median ratio locally (Apple silicon) and on CI (x86_64). A temporary diagnostic job or `--nocapture` print of `RatioMeasurement` works; remove it afterwards. Note which have a cross-arch gap over 15%.

### 3. Re-point gapped tests at the matching reference and rebalance durations

**File**: `crates/simbiguity-texture/src/stone.rs`

Switch marble (and any other gapped test) to the throughput reference. Set REF_ITERS so the reference takes 25–100% of the subject's time, and raise rounds to ≥ 5. Re-measure on both architectures.

### 4. Tighten budgets from the new two-arch baselines

Set each budget to about 1.5× the larger measured baseline. Marble must come back well below 135×. Update each test's `///` doc comment with both measured baselines, so a learner sees why the number is what it is.

## Reused existing code

- `measure_interleaved_ratio`, `check_ratio_budget`, `reference_work_loop`, `RatioMeasurement` from `crates/simbiguity-core/src/timing.rs`
- `F64x2` from `simbiguity-math` (the SIMD type marble's `marble_sample_x2` uses), as a model for the throughput reference
- `TIMING_TEST_INVENTORY` in `repo-rules/src/timing_budget.rs`, which must stay in sync if test names change

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `marble_512_generation_time` | ≤ 80 | — | target | ratio budget after recalibration, down from the 135× stopgap |
| `marble_512_generation_time` | ≤ 0.15 | — | target | relative gap between Apple-silicon and x86_64 median ratios |
| `reference_work_loop_is_deterministic_and_finite` | 1 | — | required | existing determinism test still passes |

## Scenarios to Demonstrate

- CI (x86_64) runs the ratio tests green five runs in a row with no reruns.
- A deliberately slowed marble bake (for example 1.5× the work) fails on both the Mac and CI.
- Running `cargo test -p simbiguity-texture` with full parallelism doesn't push marble's median past its budget.