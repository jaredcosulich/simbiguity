---
title: "A 1-up-1-down staircase settles on the exact birth–death stationary law (mean 0.300000, SD 0.0182574, exactly 50% correct) and 3-down-1-up on the exact Markov-chain mean 0.342669 rather than Levitt's approximation"
mode: backend
createdAt: "2027-01-02T09:17:13Z"
source: manual
---

## Summary

The perception demo's adaptive staircase (`Staircase` in `crates/simbiguity-perception/src/psychometric.rs`) is checked in one place: `two_down_one_up_converges` in `crates/simbiguity-perception/tests/acceptance.rs` checks that a 2-down 1-up run's reversal mean lands within ±2% of Levitt's 70.71% point. That is Levitt's (1971) small-step approximation. A staircase on a fixed linear lattice with a known observer is a **finite Markov chain**, so its long-run behaviour has exact answers:

1. **1-up 1-down is a birth–death chain.** Detailed balance gives the exact stationary distribution over levels, `π(k+1)/π(k) = (1 − ψ(x_k))/ψ(x_{k+1})`. For a yes/no observer ψ = Φ((x − 0.30)/0.05) on the lattice 0.10, 0.11, …, 0.50, the stationary **mean is 0.300000** (by symmetry) and the **standard deviation is 0.0182574**. A python simulation over 3 seeds of 20,000 trials gives means 0.3010, 0.2996, 0.3001 and SDs 0.01828, 0.01822, 0.01826.
2. **A counting identity.** In a 1-up 1-down run every correct answer is one step down and every error one step up, so `#correct − #incorrect` equals the net level change, at most 40 levels. The fraction correct over N trials is **exactly 0.5 ± 20/N**, which is 0.5 ± 0.001 at 20,000 trials. It holds for any observer, as long as the walls are never hit.
3. **3-down 1-up, exact chain rather than Levitt.** The (level, streak) chain with 41 × 3 states, solved for its stationary vector, gives **mean level 0.342669**, against Levitt's 79.37% point of 0.340966, and a trial-averaged proportion correct of **0.792202**. Simulation over 3 seeds: 0.34262, 0.34286, 0.34305 and 0.7932, 0.7931, 0.7920.

## Key Decisions

- **Yes/no observer, no guess or lapse.** `PsychometricFunction::try_cumulative_normal(0.30, 0.05, 0.0, 0.0)` makes the 1-up 1-down chain symmetric about 0.30, so its exact mean is the threshold itself, a clean closed form. The walls at 0.10 and 0.50 sit 4σ out and are never reached in practice. The test asserts that the history never touches them, because a wall hit would break the counting identity.
- **Start on the lattice.** Start at 0.30 with `StaircaseStepMode::Linear(0.01)`. Repeated ±0.01 drifts by about 1e-16 per step. The test snaps each recorded stimulus to the nearest lattice point when it bins levels, and uses the raw values for means.
- **Discard 200 burn-in trials, then average 20,000 trials over 5 seeds.** Level autocorrelation makes the per-run SE about 0.0006 for the mean, so ±0.002 is about 3σ for one seed and tighter for the 5-seed average. The SD gets ±5%.
- **The exact chain is computed in the test.** A 123-state transition matrix solved by power iteration to 1e-14 is cheap. Assert its mean (0.342669) and proportion correct (0.792202) as literals beside the simulated values, so the reference itself is pinned.

## Implementation

### 1. Stationary-chain helper

**File**: `crates/simbiguity-perception/src/psychometric.rs`

Add `StaircaseRule::stationary_levels(observer, lattice_min, lattice_max, step) -> Result<Vec<(f64, f64)>, PerceptionError>`, the exact stationary distribution over lattice levels for a D-down 1-up rule, by power iteration on the (level, streak) chain. It goes beside `target_proportion`, which already special-cases `up == 1`. Reject `up != 1` with a clear error (out of scope here).

### 2. Acceptance tests

**File**: `crates/simbiguity-perception/tests/staircase_chain.rs` (new)

- `one_up_one_down_long_run_mean_is_the_threshold`: 5 seeds × 20,000 trials. Mean level against 0.300000.
- `one_up_one_down_level_spread_matches_detailed_balance`: SD against 0.0182574.
- `one_up_one_down_fraction_correct_is_exactly_one_half`: per run, |frac − 0.5| ≤ 20/N.
- `three_down_one_up_long_run_mean_matches_exact_chain`: mean level against 0.342669.
- `three_down_one_up_proportion_correct_matches_exact_chain`: against 0.792202.
- `stationary_levels_helper_matches_detailed_balance_for_one_down`: the helper's 1-down output equals the product formula to 1e-12.

## Reused existing code

- `Staircase::try_new`, `Staircase::with_model_observer`, `StaircaseState::history`, `StaircaseRule::one_down_one_up`, `StaircaseRule::three_down_one_up`, `StaircaseRule::target_proportion`, `PsychometricFunction::try_cumulative_normal` in `crates/simbiguity-perception/src/psychometric.rs`
- `normal_cdf` in `crates/simbiguity-perception/src/detection.rs`
- `two_down_one_up_converges` in `crates/simbiguity-perception/tests/acceptance.rs` (harness precedent)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `one_up_one_down_long_run_mean_is_the_threshold` | 0.300000 | ±0.002 | required | symmetric birth–death chain |
| `one_up_one_down_level_spread_matches_detailed_balance` | 0.0182574 | ±5% | required | SD of π(k), step 0.01, σ = 0.05 |
| `one_up_one_down_fraction_correct_is_exactly_one_half` | 0.5 | ±0.001 | required | counting identity, 20,000 trials |
| `three_down_one_up_long_run_mean_matches_exact_chain` | 0.342669 | ±0.002 | required | 123-state stationary vector; Levitt approx 0.340966 |
| `three_down_one_up_proportion_correct_matches_exact_chain` | 0.792202 | ±0.005 | required | Levitt 0.5^(1/3) = 0.793701 |
| `stationary_levels_helper_matches_detailed_balance_for_one_down` | 0 | ±1e-12 | target | helper vs product formula |

## Scenarios to Demonstrate

- Perception demo, staircase panel: a level-occupancy histogram fills in under the dashed exact stationary distribution. For 3-down 1-up, the exact-chain mean and Levitt's 79.4% point are drawn as two tick marks 0.0017 apart, with the run settling on the exact one.