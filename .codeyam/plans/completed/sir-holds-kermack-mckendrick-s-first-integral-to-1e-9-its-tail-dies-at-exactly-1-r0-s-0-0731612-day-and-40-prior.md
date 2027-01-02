---
title: "SIR holds Kermack–McKendrick's first integral to 1e-9, its tail dies at exactly γ(1−R0·s∞)=0.0731612/day, and 40% prior immunity leaves exactly 25.0302% never infected"
mode: backend
createdAt: "2027-01-02T09:15:29Z"
source: manual
---

## Summary

The SIR engine (`Sir` in `crates/simbiguity-epidemics/src/lib.rs`, RK4 with substeps h ≤ 0.05/max(β + γ, 1)) is pinned on the early growth rate, the peak prevalence at R0 = 2.5 and 4, the R0 = 2 final size and herd immunity (`crates/simbiguity-epidemics/tests/growth_and_peak.rs`, `crates/simbiguity-epidemics/tests/acceptance.rs`). Three further exact properties of Kermack–McKendrick (1927) are untested (Hethcote 2000, *SIAM Review* 42:599; Keeling & Rohani, *Modeling Infectious Diseases*, §2.1):

1. **The first integral.** `H = S + I − (N/R0)·ln S` is exactly constant along every SIR trajectory. A good integrator must hold it: python RK4 at the engine's h = 0.05 day keeps |ΔH|/N at **3e-13** over 400 days (R0 = 2.5, γ = 0.1/day, N = 1e6, I0 = 10).
2. **The tail decays at a known rate.** Once S has settled at S∞, `İ = γ(R0·S∞/N − 1)·I`, so I dies out at **γ(1 − R0·s∞) = 0.0731612 per day**, where s∞ = 0.1073552 solves `s = e^{−R0(1−s)}`. The emulation measures 0.0731605 over days 200–300.
3. **Pre-existing immunity.** With 40% already recovered at t = 0, the same invariant gives `ln(s∞/s0) = R0(s∞ − s0)` with s0 = 0.6. It is solved with the I0 = 10 correction from the exact invariant: **s∞ = 0.250302**, so only 35.0% more of the population is ever infected (against 89.3% with no prior immunity). The emulation ends at 0.250302.

## Key Decisions

- **Assert the invariant on every output step, not only at the end.** Step the model in 1-day `step(Seconds(1.0))` calls for 400 days and track max |H_t − H_0|/N. A clamp in `substep` (S or I clamped to [0, N]) firing would show up as a jump, so the test also proves the clamps never act on a normal epidemic.
- **Fit the tail rate by a log-linear fit of I over t ∈ [200, 300] days**, when I has fallen from about 84 to about 0.06 people. The continuous model has no discreteness problem there. Expected γ(1 − R0·s∞) comes from a bisection on `s = e^{−R0(1−s)}` in the test, with the literal asserted beside it.
- **Pre-immunity via `Sir::with_initial_recovered(params, 10.0, 400_000.0)`.** The expected s∞ comes from the exact invariant with s0 = 0.6 − I0/N, so no small-I0 approximation leaks into the tolerance.

## Implementation

### 1. Invariant accessor

**File**: `crates/simbiguity-epidemics/src/lib.rs`

Add `Sir::kermack_mckendrick_invariant(&self) -> f64` returning `S + I − (N/R0)·ln S` (NaN-safe for S = 0: return `f64::INFINITY`). Also add the free function `final_susceptible_fraction_with_immunity(r0, s0, i0) -> Result<f64, EpidemicsError>`, which solves the invariant by bisection. It sits next to `final_size` and reuses its bracketing approach.

### 2. Acceptance tests

**File**: `crates/simbiguity-epidemics/tests/sir_invariants.rs` (new)

- `sir_first_integral_is_conserved_through_the_epidemic`: R0 = 2.5, γ = 0.1, N = 1e6, I0 = 10, 400 daily steps. Max |ΔH|/N.
- `sir_tail_decays_at_gamma_one_minus_r0_s_infinity`: the same run, fitted rate over days 200–300 against 0.0731612.
- `sir_final_susceptible_matches_the_final_size_relation`: S(400)/N against 0.1073552 (the R0 = 2.5 complement of `final_size`, which is only pinned at R0 = 2 today).
- `preimmune_population_final_susceptible_matches_invariant`: 40% initially recovered, 600 days. S/N against 0.250302.
- `final_susceptible_with_immunity_helper_matches_closed_form`: the helper at (2.5, 0.6 − 1e-5, 1e-5) gives 0.250302, and at (2.5, 1 − 1e-5, 1e-5) it returns 1 − `final_size(2.5)`.

## Reused existing code

- `Sir::new`, `Sir::with_initial_recovered`, `Sir::state`, `SirParams::from_r0`, `final_size` in `crates/simbiguity-epidemics/src/lib.rs`
- the harness style of `crates/simbiguity-epidemics/tests/growth_and_peak.rs`
- `crates/simbiguity-epidemics/src/compartments/mod.rs` (re-export point for the new helper)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sir_first_integral_is_conserved_through_the_epidemic` | 0 | ±1e-9 | required | max \|ΔH\|/N over 400 days, H = S + I − (N/R0) ln S |
| `sir_tail_decays_at_gamma_one_minus_r0_s_infinity` | 0.0731612 per day | ±0.5% | required | γ(1 − R0·s∞), s∞ = 0.1073552 |
| `sir_final_susceptible_matches_the_final_size_relation` | 0.1073552 | ±1e-5 | required | s = e^{−R0(1−s)}, R0 = 2.5 |
| `preimmune_population_final_susceptible_matches_invariant` | 0.250302 | ±1e-5 | required | ln(s∞/s0) = R0(s∞ − s0), s0 = 0.6 |
| `final_susceptible_with_immunity_helper_matches_closed_form` | 0.250302 | ±1e-9 | target | bisection helper |

## Scenarios to Demonstrate

- Epidemic demo with a "40% already immune" toggle: the outbreak curve shrinks, and the final-susceptible readout lands on 25.0%, with the dashed invariant-predicted line. A log-scale tail plot shows I dying out on the 0.0732/day slope.