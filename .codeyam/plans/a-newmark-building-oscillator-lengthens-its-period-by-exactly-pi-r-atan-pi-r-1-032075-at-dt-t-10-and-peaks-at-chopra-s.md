---
title: "A Newmark building oscillator lengthens its period by exactly pi r / atan(pi r) (1.032075 at dt = T/10) and peaks at Chopra's closed forms: 1.854468 for a step load, pi/2 for a half-sine pulse"
mode: backend
createdAt: "2027-01-01T16:56:24Z"
source: manual
---

## Summary

The quakes engine's building oscillator, `SdofOscillator::step_newmark` (`crates/simbiguity-quakes/src/structures.rs`), integrates `u'' + 2ζω u' + ω² u = −a_g(t)` with Newmark average acceleration (γ = 1/2, β = 1/4). Its four current checks (`crates/simbiguity-quakes/tests/acceptance.rs`) are loose or partial:

- `sdof_free_vibration_period_matches_two_pi_root_m_over_k` accepts ± 1e-3 s at Δt = T/500.
- `sdof_undamped_newmark_conserves_energy` checks energy only.
- `sdof_resonant_amplification_is_one_over_two_zeta` accepts 10.0 ± 0.3.
- `response_spectrum_peaks_near_s_carrier_period` is qualitative.

None of them pins the integrator to a closed form that includes its own time-step error, and none checks a transient peak. Three exact results cover both, and all three are textbook (Chopra, *Dynamics of Structures*, §4.3, §4.8 and §5.4):

1. **Period elongation.** With no damping, average acceleration has no amplitude decay. Its discrete rotation angle per step is exactly θ = 2·atan(ωΔt/2). So the computed period is T̄ = 2πΔt/θ, which gives T̄/T = πr / atan(πr) with r = Δt/T: **1.008171** at r = 0.05, **1.032075** at r = 0.1, **1.120033** at r = 0.2 and **1.564718** at r = 0.5.
2. **Suddenly applied constant load.** The damped step response peaks at u_max/u_st = 1 + exp(−πζ/√(1−ζ²)), which is **1.854468** at ζ = 0.05.
3. **Half-cycle sine pulse.** When the pulse lasts half the natural period (t_d/T = 1/2, ζ = 0), the peak is u_max/u_st0 = **π/2 = 1.570796**.

This plan adds those three checks, with second-order convergence for the two transients, and writes the numbers into the capability text.

## Investigation

- **Exact discrete period, not a zero-crossing estimate.** With ζ = 0 and a_g = 0, the Newmark update is a linear two-step recurrence: u_{n+1} − 2cos θ·u_n + u_{n−1} = 0. Recover cos θ from three consecutive displacements, (u_{n+1} + u_{n−1}) / (2u_n), taken at a step where |u_n| is near its peak so the division is well conditioned. That should match the closed form to round-off. A scratch re-implementation of `step_newmark` in double precision gave that, and it also showed that linearly interpolated zero crossings over 400 s are only good to 1e-6 at r ≤ 0.1 and 3.4e-5 at r = 0.5. So the recurrence carries the tight check, and the crossing check stays as a looser, independent one.
- **Transient peaks, measured the way the engine is used.** Each is the largest sampled value of ω²·|u| / a₀ over the run, exactly as `response_spectrum` samples it. Sampling caps the accuracy. In the scratch reference at Δt = T/100, T/200 and T/400 the errors were:
  - step load: 6.3e-4, 1.4e-4, 2.7e-5
  - half-sine: 1.29e-3, 3.2e-4, 8.1e-5

  Each halving of Δt cuts the error by at least 3.5 (second order). The tolerances below are about 2.5× the T/200 error.
- **Sign convention.** The engine's forcing is `-ground_accel_m_s2`. A constant a_g = −a₀ therefore gives u_st = a₀/ω² > 0. The half-sine is a_g(t) = −a₀·sin(πt/t_d) for 0 ≤ t ≤ t_d and 0 afterwards, sampled at the end of each step (t = (i+1)Δt), which matches how `BuildingRow::step_with_fault` feeds the oscillator.
- **Nothing in the integrator should need to change.** If a check fails, that is an integrator bug. The fix goes in `step_newmark`, never in the expected value.

## Key Decisions

- **Closed forms are computed in the test, not hard-coded.** The tests compute πr/atan(πr), 1 + exp(−πζ/√(1−ζ²)) and π/2, and assert that each expression reproduces the table value to 1e-6. That catches a mistyped formula.
- **The existing loose checks stay.** The new tests are additions. No existing tolerance is loosened, and `sdof_free_vibration_period_matches_two_pi_root_m_over_k` keeps its ± 1e-3 s.
- **Keep it in the acceptance suite.** The new tests join `crates/simbiguity-quakes/tests/acceptance.rs` next to the existing SDOF block, and `building-resonance-sdof-newmark-response-spectrum.toml` lists them in `proves`.

## Implementation

### 1. Period elongation

**File**: `crates/simbiguity-quakes/tests/acceptance.rs`

Add three groups of tests. Each uses T = 1 s, ζ = 0 and `with_initial_state(1.0, 0.0)`, with r = Δt/T ∈ {0.05, 0.1, 0.2, 0.5} (suffixes `r005`, `r010`, `r020`, `r050`). They share one private driver.

- `newmark_recurrence_period_elongation_<r>`: T̄ from the three-term recurrence, averaged over steps where |u_n| ≥ 0.5, compared with πr/atan(πr) to 1e-9 relative.
- `newmark_crossing_period_elongation_<r>`: T̄ from interpolated upward zero crossings over 400 s, compared to 5e-6 relative for r ≤ 0.1 and 1e-4 for r ≥ 0.2.
- `newmark_undamped_peak_displacement_stays_one`: the peak displacement over each run stays 1 within 1e-9, because average acceleration adds no numerical damping. This compares positions only; energy is already covered by `sdof_undamped_newmark_conserves_energy`.

### 2. Step load

**File**: `crates/simbiguity-quakes/tests/acceptance.rs`

Add `sdof_step_load_overshoot_matches_one_plus_exp_minus_pi_zeta`: T = 1 s, ζ = 0.05, a_g = −1 m/s² for 5 s from rest, peak ω²·u at Δt = T/200 compared with 1.854468. Then add `sdof_step_load_overshoot_converges_at_second_order`, which takes the error at Δt = T/100, T/200 and T/400 and asserts that each ratio is ≥ 3.5.

### 3. Half-sine pulse

**File**: `crates/simbiguity-quakes/tests/acceptance.rs`

Add `sdof_half_sine_pulse_peak_is_pi_over_two_at_td_half_tn`: T = 1 s, ζ = 0, t_d = 0.5 s, run for 3 s, peak ω²·|u| at Δt = T/200 compared with π/2. Then add `sdof_half_sine_pulse_peak_converges_at_second_order`, with the same three step sizes and each ratio ≥ 3.5.

### 4. Capability text

**File**: `crates/simbiguity-quakes/capabilities/building-resonance-sdof-newmark-response-spectrum.toml`

Add the three results with their numbers to `description`, and add the new tests to `proves`. Chopra (5th ed.) is already the cited reference.

## Reused existing code

- `SdofOscillator::new`, `SdofOscillator::with_initial_state`, `SdofOscillator::step_newmark`, `SdofOscillator::omega_n`, `SdofOscillator::stiffness_per_mass` (`crates/simbiguity-quakes/src/structures.rs`)
- The zero-crossing loop in `sdof_free_vibration_period_matches_two_pi_root_m_over_k` (`crates/simbiguity-quakes/tests/acceptance.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `newmark_recurrence_period_elongation_r005` | 1.008171 | 1e-9 rel | required | T̄/T; θ = 2·atan(ωΔt/2), Chopra §5.4 |
| `newmark_recurrence_period_elongation_r010` | 1.032075 | 1e-9 rel | required | T̄/T |
| `newmark_recurrence_period_elongation_r020` | 1.120033 | 1e-9 rel | required | T̄/T |
| `newmark_recurrence_period_elongation_r050` | 1.564718 | 1e-9 rel | required | T̄/T |
| `newmark_crossing_period_elongation_r005` | 1.008171 | 5e-6 rel | required | T̄/T over 400 s |
| `newmark_crossing_period_elongation_r010` | 1.032075 | 5e-6 rel | required | T̄/T over 400 s |
| `newmark_crossing_period_elongation_r020` | 1.120033 | 1e-4 rel | required | T̄/T over 400 s |
| `newmark_crossing_period_elongation_r050` | 1.564718 | 1e-4 rel | required | T̄/T over 400 s |
| `newmark_undamped_peak_displacement_stays_one` | 1.0 | 1e-9 | required | no numerical damping at ζ = 0 |
| `sdof_step_load_overshoot_matches_one_plus_exp_minus_pi_zeta` | 1.854468 | 4e-4 abs | required | u_max/u_st, ζ = 0.05, Δt = T/200; Chopra §4.3 |
| `sdof_step_load_overshoot_converges_at_second_order` | ≥ 3.5 | — | required | error ratio per Δt halving, T/100 → T/200 → T/400 |
| `sdof_half_sine_pulse_peak_is_pi_over_two_at_td_half_tn` | 1.570796 | 8e-4 abs | required | u_max/u_st0, t_d/T = 1/2, ζ = 0, Δt = T/200; Chopra §4.8 |
| `sdof_half_sine_pulse_peak_converges_at_second_order` | ≥ 3.5 | — | required | error ratio per Δt halving, T/100 → T/200 → T/400 |

## Scenarios to Demonstrate

- The quakes town scene (`site/demos/quakes/#scene=town`), unchanged, with the capability card listing the period-elongation, step-load and half-sine checks and their numbers