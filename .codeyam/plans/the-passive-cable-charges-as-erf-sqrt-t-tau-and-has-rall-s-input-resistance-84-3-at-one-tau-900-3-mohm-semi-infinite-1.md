---
title: "The passive cable charges as erf(sqrt(t/tau)) and has Rall's input resistance: 84.3% at one tau, 900.3 MOhm semi-infinite, 1/cosh(1) over one lambda"
mode: backend
createdAt: "2026-12-31T17:27:03Z"
source: manual
---

## Summary

The passive cable (`crates/simbiguity-neurons/src/cable.rs`) is checked against one closed form: the steady-state length constant `λ = sqrt(d·R_m/(4·R_i))`, in `cable::tests::passive_cable_length_constant` (±1%). Linear cable theory has three more exact results that every neuroscience text derives, and none is tested:

1. **Input resistance of a semi-infinite cable**, injected at its sealed end: `R_∞ = (2/π)·sqrt(R_m·R_i)·d^(−3/2)` (Rall 1959; Jack, Noble & Tsien, *Electric Current Flow in Excitable Cells*, 1975, ch. 3; Koch, *Biophysics of Computation*, 1999, eq. 2.20). For the existing test's cable (`d = 1 µm`, `R_m = 20 000 Ω·cm²`, `R_i = 100 Ω·cm`) that is **900.32 MΩ**. A 0.05 nA step therefore settles to **45.016 mV** at the end.
2. **Cable charging is not RC charging.** After a current step at `x = 0` of a semi-infinite cable, `V(0,t)/V(0,∞) = erf(sqrt(t/τ_m))` (Rall 1969; Jack, Noble & Tsien eq. 3.28). At `t = τ_m` the end has reached **erf(1) = 0.84270**, not the isopotential cell's `1 − e⁻¹ = 0.63212`. At `t = τ_m/2` it is **erf(√½) = 0.68269**.
3. **Finite sealed cable.** One length constant long (`L = λ`), sealed at both ends: `V(L)/V(0) = 1/cosh(1) = 0.64805`, and `R_in = R_∞·coth(1) = 1182.15 MΩ`.

## Investigation

- `Compartmental::try_passive_uniform(count, compartment_length_um, diameter_um, r_m, r_i, c_m, e_rest)` builds a uniform passive cable. `CompartmentalInput::SetCurrentNa { compartment, current_na }` injects current, and `state()` exposes `voltages_mv` and `positions_mm` (compartment centres). See `crates/simbiguity-neurons/src/cable.rs`.
- The voltage step is backward Euler through the Thomas algorithm (module docs, lines 16–21), so it is first order in `dt`. Transient checks need `dt ≪ τ_m`: `τ_m = R_m·C_m = 20 ms`, so `dt = 0.01 ms`.
- Discretisation: compartment 0's voltage sits at its centre, `x₀ = dx/2`, not at the sealed end. A check computation of this exact compartment chain for this plan gives these results:
  - semi-infinite, `dx = 20 µm`: `V₀/I` = 887.67 MΩ, which equals `R_∞·exp(−x₀/λ)` = 887.67 to 5 digits.
  - `dx = 10 µm`: 893.97 MΩ vs 893.97 continuum-at-centre.
  - finite `L = λ` with 100 compartments: `V₀/I` = 1177.66 MΩ vs `R_∞·cosh((L − x₀)/λ)/sinh(1)` = 1177.66 MΩ. The end-to-start ratio is 0.650534 vs continuum-at-centres `cosh(x₀/λ)/cosh((L − x₀)/λ)` = 0.650531.
  - charging, `dx = 20 µm` with a Crank–Nicolson reference: `V₀(τ)/V₀(∞)` = 0.84047 vs erf(1) = 0.84270 (−0.27%).

  So the tests must compare at the compartment centres, or extrapolate to `x = 0` with the analytic profile. Comparing compartment 0 directly with the `x = 0` formula would build in a −1.4% bias at 20 µm.
- `crates/simbiguity-neurons/capabilities/passive-cable-equation-and-compartmental-axial-currents.toml` lists the existing length-constant test only.

## Key Decisions

- **All three are `required`.** They are exact solutions of the linear cable equation that the compartment chain discretises. Tolerances (±0.5%) cover the measured `O(dx/λ)` and `O(dt/τ)` discretisation error at `dx ≤ 10 µm`, `dt = 0.01 ms`, with 2× margin.
- **Compare like with like.** Each test evaluates the continuum solution at `positions_mm[j]`, using the cable's own `x₀`, and reports the implied `x = 0` value in its message. A grid-refinement assertion (error at 5 µm < error at 10 µm) proves convergence, so a constant offset cannot pass by accident.
- **Add `pub fn semi_infinite_input_resistance_mohm(d_um, r_m, r_i)` and `pub fn finite_sealed_input_resistance_mohm(.., length_mm)`** beside `length_constant_mm`, as the reusable references (the neurons demo can print them).
- `passive_cable_length_constant` keeps its ±1%.

## Implementation

### 1. Reference formulas

**File**: `crates/simbiguity-neurons/src/cable.rs`, or a new `crates/simbiguity-neurons/src/cable_theory.rs` if cable.rs passes its ~600-line seam. Add the two input-resistance functions and `pub fn semi_infinite_charging_fraction(t_over_tau) -> f64` (= erf(√T)), using an `erf` from `simbiguity_math`. If none exists, add one with a ≤ 1e-12 error test against tabulated values.

### 2. Tests (`crates/simbiguity-neurons/src/cable_theory_tests.rs`, new)

- `semi_infinite_cable_input_resistance_matches_rall`
- `semi_infinite_cable_end_settles_to_45_mv_for_50_pa`
- `cable_end_charges_as_erf_root_t_at_one_tau`
- `cable_end_charges_as_erf_root_t_at_half_tau`
- `cable_charges_faster_than_an_isopotential_cell`: the fraction at τ exceeds 0.632 by more than 0.2.
- `one_lambda_sealed_cable_attenuates_to_one_over_cosh_one`
- `one_lambda_sealed_cable_input_resistance_is_r_inf_coth_one`
- `cable_theory_error_shrinks_with_refinement`

### 3. Capability

Add Rall 1959/1969 and Jack, Noble & Tsien 1975 references, and the new tests to `proves`.

## Reused existing code

- `Compartmental::{try_passive_uniform, apply, try_step_ms, state}`, `length_constant_mm` (`crates/simbiguity-neurons/src/cable.rs`)
- `solve_tridiagonal` (`crates/simbiguity-neurons/src/tridiagonal.rs`)
- The interpolation pattern of `passive_cable_length_constant`
- `simbiguity_math::float` (exp, cosh, sqrt)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `semi_infinite_cable_input_resistance_matches_rall` | 900.32 | ±0.5% | required | MΩ; `(2/π)·sqrt(R_m R_i)·d^-1.5`, d=1 µm, R_m=20 000 Ω·cm², R_i=100 Ω·cm, 8.5 λ cable, extrapolated to x=0 |
| `semi_infinite_cable_end_settles_to_45_mv_for_50_pa` | 45.016 | ±0.5% | required | mV at x=0 for a 0.05 nA step |
| `cable_end_charges_as_erf_root_t_at_one_tau` | 0.84270 | ±0.5% | required | `V(0,τ)/V(0,∞) = erf(1)`, dx ≤ 10 µm, dt = 0.01 ms |
| `cable_end_charges_as_erf_root_t_at_half_tau` | 0.68269 | ±0.5% | required | `erf(sqrt(1/2))` |
| `one_lambda_sealed_cable_attenuates_to_one_over_cosh_one` | 0.64805 | ±0.5% | required | `V(L)/V(0)`, L = λ = 0.7071 mm, sealed ends |
| `one_lambda_sealed_cable_input_resistance_is_r_inf_coth_one` | 1182.15 | ±0.5% | required | MΩ |
| `cable_charges_faster_than_an_isopotential_cell` | 0.63212 | > +0.2 | target | the isopotential value the cable must beat at t = τ |
| `cable_theory_error_shrinks_with_refinement` | 2.0 | ≥ 1.6 | target | error ratio, dx = 10 µm vs 5 µm (first order) |

`passive_cable_length_constant` (±1%) keeps its tolerance.

## Scenarios to Demonstrate

- The neurons demo's passive-dendrite panel: a current-step button plots the end voltage charging, overlaid with `erf(sqrt(t/τ))` and the slower RC curve `1 − e^(−t/τ)`. A readout shows the 84% vs 63% reached at one τ.
- A short sealed dendrite one λ long, showing the voltage profile `cosh((L−x)/λ)/cosh(L/λ)` and an input-resistance readout of about 1.18 GΩ, beside the 0.90 GΩ of an effectively infinite cable.