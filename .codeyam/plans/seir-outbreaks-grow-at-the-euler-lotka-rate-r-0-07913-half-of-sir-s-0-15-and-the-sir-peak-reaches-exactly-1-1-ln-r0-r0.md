---
title: "SEIR outbreaks grow at the Euler–Lotka rate r = 0.07913, half of SIR's 0.15, and the SIR peak reaches exactly 1 − (1 + ln R0)/R0 = 0.2335"
mode: backend
createdAt: "2027-01-02T03:09:29Z"
source: manual
---

## Summary

The epidemics engine's deterministic compartment models, `Sir` (`crates/simbiguity-epidemics/src/lib.rs`) and `Seir` (`crates/simbiguity-epidemics/src/compartments/seir.rs`), are checked for conservation, the Kermack–McKendrick final size (`sir_final_size_r0_two`) and the timing of the peak (`epidemic_peaks_when_s_equals_n_over_r0`) in `crates/simbiguity-epidemics/tests/acceptance.rs`. Two textbook closed forms that the demo's story rests on are unchecked:

1. **How fast an outbreak grows at first.** Linearising SEIR about S = N gives (λ + σ)(λ + γ) = βσ. So the early exponential growth rate r is the positive root of

   (1 + r/σ)(1 + r/γ) = R₀

   (Wallinga & Lipsitch 2007, *Proc. R. Soc. B* 274:599; Anderson & May 1991). With R₀ = 2.5, σ = 0.2 and γ = 0.1 per unit time, **r = 0.079129**, a doubling time of 8.760. SIR with the same R₀ and γ grows at γ(R₀ − 1) = **0.15000**. The latent period alone slows the rise to **0.52753** of the SIR rate, at the same R₀ and final size. That is the point the demo should be able to show.

2. **How high the SIR peak goes.** From dI/dS = −1 + N/(R₀S), the exact peak prevalence for a vanishingly small seed is

   I_max / N = 1 − (1 + ln R₀) / R₀

   (Hethcote 2000, *SIAM Review* 42:599, §2; Keeling & Rohani 2008, §2.1). That is **0.233484** at R₀ = 2.5 and **0.403426** at R₀ = 4.

## Investigation

- **Values** were computed in a scratch python3 check: the quadratic r² + (σ + γ)r + σγ(1 − R₀) = 0 gives r = 0.0791288, and the peak formula as above.
- **Measuring the growth rate.** N = 1e9 with one initial infective. The other eigenvalue is −(σ + γ) − r = −0.379, so the start-up transient decays by e^{−0.379·60} ≈ 1e-10 by t = 60. The test takes the log-slope of I between t = 60 and t = 120. Over that window I grows ~1.2e4-fold while S/N stays above 1 − 1e-4, so depletion changes r by under 1e-4 relative. The same slope is also taken on E. Both must agree.
- **Peak prevalence with a finite seed.** The exact peak for S₀ = N − I₀ is I₀ + S₀ − (N/R₀)(1 + ln(R₀S₀/N)). With N = 1e6 and I₀ = 1 it differs from the vanishing-seed formula by ~1e-6, far inside the band. `peak_infected` is recorded at step boundaries. At dt = 0.1 the sampling error near the flat top is ~I″dt²/8, ~1e-7 of N.
- **Time units.** Both models step in `Seconds`, read as generic time units consistent with 1/γ (the `SirState` doc comment says so). No wall-clock meaning is implied.

## Key Decisions

- **The models change, not the expected value.** r and I_max are computed in the test from the formulas above. If a required row misses, check the RK4 sub-stepping and the β S I / N force term in each model before touching a band.
- **SEIR against SIR is its own row.** The ratio 0.5275 is the teaching point: same R₀, much slower start. It is checked directly so a shared bug in both growth rates cannot hide.
- **No existing check loosens.** `sir_final_size_r0_two`, `epidemic_peaks_when_s_equals_n_over_r0` and the conservation checks keep their limits.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-epidemics/tests/growth_and_peak.rs` (new)

Helper `log_slope(samples: &[(f64, f64)]) -> f64` (least-squares slope of ln y against t).

- `seir_early_growth_rate_matches_euler_lotka`: R₀ = 2.5, σ = 0.2, γ = 0.1, N = 1e9, I₀ = 1, dt = 0.1. Slope of ln I over t ∈ [60, 120].
- `seir_exposed_grows_at_the_same_rate`: the slope of ln E over the same window, divided by the slope of ln I.
- `sir_early_growth_rate_is_gamma_times_r0_minus_one`: the same R₀ and γ in `Sir`.
- `seir_rises_at_about_half_the_sir_rate`: r_SEIR / r_SIR.
- `sir_peak_prevalence_at_r0_2_5_matches_closed_form`: N = 1e6, I₀ = 1, γ = 0.1, dt = 0.1, run to t = 400. `peak_infected / N`.
- `sir_peak_prevalence_at_r0_4_matches_closed_form`: the same at R₀ = 4.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-epidemics/src/lib.rs`, `crates/simbiguity-epidemics/src/compartments/seir.rs`

Check the derivative functions and the sub-step count against `dt`.

### 3. Capability text

**File**: `crates/simbiguity-epidemics/capabilities/deterministic-sir-seir-compartmental-models.toml`

Add the early growth rate (1 + r/σ)(1 + r/γ) = R₀ and the peak prevalence 1 − (1 + ln R₀)/R₀ to `description`, and the new tests to `proves`.

## Reused existing code

- `Sir`, `SirParams::from_r0`, `SirState::{infected, peak_infected}` (`crates/simbiguity-epidemics/src/lib.rs`)
- `Seir`, `SeirParams::from_r0`, `SeirState::{exposed, infected}` (`crates/simbiguity-epidemics/src/compartments/seir.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `seir_early_growth_rate_matches_euler_lotka` | 0.079129 | ±0.1% | required | positive root of (1 + r/σ)(1 + r/γ) = R₀, R₀ = 2.5, σ = 0.2, γ = 0.1 |
| `seir_exposed_grows_at_the_same_rate` | 1.0000 | ±0.1% | required | slope ln E / slope ln I over t ∈ [60, 120] |
| `sir_early_growth_rate_is_gamma_times_r0_minus_one` | 0.15000 | ±0.1% | required | γ(R₀ − 1) |
| `seir_rises_at_about_half_the_sir_rate` | 0.52753 | ±0.2% | required | r_SEIR / r_SIR at the same R₀ and γ |
| `sir_peak_prevalence_at_r0_2_5_matches_closed_form` | 0.233484 | ±2e-4 | required | 1 − (1 + ln R₀)/R₀ |
| `sir_peak_prevalence_at_r0_4_matches_closed_form` | 0.403426 | ±2e-4 | required | R₀ = 4 |

## Scenarios to Demonstrate

- The epidemics demo with SIR and SEIR curves side by side at R₀ = 2.5: SEIR rising at about half the pace on a log axis, and the SIR peak marked at 23.3% of the population