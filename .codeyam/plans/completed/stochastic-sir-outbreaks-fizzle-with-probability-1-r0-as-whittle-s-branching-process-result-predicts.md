---
title: "Stochastic SIR outbreaks fizzle with probability 1/R0, as Whittle's branching-process result predicts"
mode: backend
createdAt: "2026-12-30T21:03:21Z"
source: manual
---

## Summary

The epidemics demo's exact stochastic SIR (`GillespieSir` in `crates/simbiguity-epidemics/src/gillespie.rs`) is only checked qualitatively near threshold: `gillespie_outbreaks_fizzle_near_threshold` asserts "at least 15 of 64 runs fade out". Branching-process theory gives the exact number. With one index case in a large susceptible population, the probability that the outbreak dies out early is **1/R0** (Whittle 1955, *The outcome of a stochastic epidemic*, Biometrika 42:116), and with `i0` index cases it is **(1/R0)^i0**. Below threshold (R0 ≤ 1) every outbreak is minor. This plan pins those probabilities, so the demo's "why do some outbreaks fizzle?" readout is a quantitative result and not an anecdote.

## Key Decisions

- **Minor vs major is read from the bimodal final size.** At N = 1000 and R0 = 2 the deterministic final size is 0.7968 N (already pinned by `sir_final_size_r0_two`), and minor outbreaks stay in the tens. A run counts as minor when `recovered ≤ 0.1 N` at extinction. That cut sits in the empty gap between the two modes, so the classification does not depend on where exactly it is placed. Confirm the gap empirically at execution: a histogram of final sizes should be empty within ±5% of N around the cut.
- **The run count is sized for the tolerance.** 4,000 seeded runs give a binomial standard error of 0.0079 at p = 0.5. A ±0.03 tolerance is about 4σ, so the check is deterministic for fixed seeds and still meaningful.
- **Finite N biases the probability slightly upward** (depletion of susceptibles during the early phase). At N = 1000 the bias is well inside the tolerance. The plan does not use a small N to save time.
- The existing qualitative test stays: it guards a different operating point (R0 = 1.35, N = 100).

## Implementation

### 1. Minor-outbreak probability tests

**File**: `crates/simbiguity-epidemics/tests/acceptance.rs`

Add a helper `minor_outbreak_fraction(r0, i0, runs)` that builds `GillespieSirParams::from_r0(r0, 0.2, 1000)`, runs each seeded `GillespieSir::new(params, i0, seed)` to `is_extinct()`, and returns the fraction with `recovered ≤ 100`. Tests:

- `gillespie_minor_outbreak_probability_is_one_over_r0`: R0 = 2, i0 = 1 → 0.5.
- `gillespie_minor_outbreak_probability_at_r0_1_5`: R0 = 1.5, i0 = 1 → 0.6667.
- `gillespie_two_index_cases_square_the_fizzle_probability`: R0 = 2, i0 = 2 → 0.25.
- `gillespie_subcritical_outbreaks_are_all_minor`: R0 = 0.8 → 1.0.

### 2. Expose the analytic value

**File**: `crates/simbiguity-epidemics/src/gillespie.rs`

Add `GillespieSirParams::minor_outbreak_probability(i0)` returning `min(1, 1/R0)^i0`, so the demo readout and the tests share one formula, with a unit test for R0 ≤ 1 returning 1.

## Reused existing code

- `GillespieSir`, `GillespieSirParams::from_r0`, `GillespieSir::is_extinct` from `crates/simbiguity-epidemics/src/gillespie.rs`
- Seeded-run loop pattern from `gillespie_outbreaks_fizzle_near_threshold` in `crates/simbiguity-epidemics/tests/acceptance.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gillespie_minor_outbreak_probability_is_one_over_r0` | 0.5 | ±0.03 | required | Whittle 1955, R0 = 2, N = 1000, 4,000 runs |
| `gillespie_minor_outbreak_probability_at_r0_1_5` | 0.6667 | ±0.03 | required | 1/R0 |
| `gillespie_two_index_cases_square_the_fizzle_probability` | 0.25 | ±0.03 | required | (1/R0)^2 |
| `gillespie_subcritical_outbreaks_are_all_minor` | 1.0 | 0 | required | R0 = 0.8 |
| `gillespie_minor_outbreak_probability_is_one_over_r0` | ≤ 10 s | — | advisory | wall time of the 4,000-run test in a release test build |

## Scenarios to Demonstrate

- Epidemics demo, R0 = 2 with one patient zero: rerunning shows about half the outbreaks fizzle, and the readout states the 1/R0 = 50% expectation next to the observed fraction.
- R0 = 0.8: every run fizzles.
- Two patients zero: fizzles drop to about a quarter.