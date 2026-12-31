---
title: "A radiating block cools exactly as the lumped Stefan-Boltzmann solution says in the thermal network"
mode: backend
createdAt: "2026-12-31T12:10:29Z"
source: manual
---

## Summary

The thermal-network engine (`crates/simbiguity-thermal`) checks its *linear* links against exact time histories. `tea_cools_to_forty_two_degrees_after_one_time_constant` and `cooling_converges_to_the_exact_exponential_as_dt_shrinks` pin Newton cooling to `T∞ + ΔT·e^{−t/τ}`. Its only *nonlinear* link, `LinkKind::Radiation` (`q = εσA(T₁⁴ − T₂⁴)`), is checked only statically: `radiation_link_flow_matches_stefan_boltzmann` checks one flow value, and the `steady_state_*radiat*` tests check resting temperatures. Nothing checks how a radiating body actually cools over time. That is the case where the step's linearisation of `T⁴` (the `Slope::Conductance` secant in `try_step`) could be wrong while every current test stays green. This matters most for the glowing-bulb, fire and lamp scenes in `scenes.rs`.

A lumped body that loses heat only by radiation has an exact closed-form history (Incropera, DeWitt, Bergman & Lavine, *Fundamentals of Heat and Mass Transfer*, 6th ed., Wiley 2007, ISBN 978-0-471-45728-2, §5.3, Eq. 5.18). Its ODE is `C dT/dt = −εσA(T⁴ − T_e⁴)`, and with `k = εσA/C` the solution is

`k·t = F(T₀) − F(T)`,   `F(T) = [ln((T − T_e)/(T + T_e)) − 2·atan(T/T_e)] / (4T_e³)`,

and in the vacuum limit `T_e → 0`, `T(t) = T₀·(1 + 3kT₀³t)^{−1/3}`. This plan adds tests that drive a `ThermalNetwork` through that cooling and match it within a stated tolerance. They also check the step's convergence order on the nonlinear link.

## Investigation

- `ThermalNetwork::try_step` (`crates/simbiguity-thermal/src/network.rs`) takes one backward-Euler step. It stamps each link with `Slope::Conductance`, the secant `G = εσA(T₁² + T₂²)(T₁ + T₂)` evaluated at the start-of-step temperatures (`solver.rs`, `enum Slope`). That step is first-order in `dt`, and the linear-link convergence test already asserts first order (error ratio ≈ 2 when dt doubles).
- Reference numbers, computed from Eq. 5.18 with `C = 1000 J/K`, `ε = 1`, `A = 0.01 m²`, `T₀ = 1000 K` and `T_e = 300 K` (`k = 5.6704e-13 K⁻³s⁻¹`): `T(600 s) = 792.869 K`, `T(1800 s) = 631.245 K`, `T(3600 s) = 527.799 K`, and the time to reach 500 K is `4397.9 s`.
- An offline replica of the secant backward-Euler update (same formula as `try_step`) lands at `T(1800 s) = 631.228 / 631.162 / 631.078 K` for dt = 1 / 5 / 10 s. The errors are −0.017 / −0.083 / −0.166 K, which is cleanly first order. That is the basis for the tolerances below: they hold for a correct implementation and fail for a sign or linearisation slip, which shifts T by kelvins.
- Vacuum limit (environment at 3 K, where the `T_e⁴` term is 1e-10 of `T⁴`): `T(1800 s) = 626.739 K` from the closed form.
- `add_boundary(kelvin)` holds the environment fixed and `add_mass(capacity, kelvin)` makes the body. Both already exist. No API change is needed.

## Key Decisions

- **Exact reference, not a finer-step run.** The expected value comes from the closed form (a test-local bisection on `F`). It never comes from the solver's own small-dt output, so a consistently wrong step cannot pass.
- **The step size is part of the claim.** The required rows fix dt = 1 s. A separate row asserts first-order convergence (error ratio for dt = 2 s vs 1 s within 2 ± 0.15), so a change to the integrator's order is noticed.
- **The `Slope::Conductance` path is tested as shipped.** If the investigation shows the error is not first order, the step gets fixed and the expectations stay where they are.
- **Mixed convection plus radiation is out of scope.** It has no closed form, and the linear part is already covered.

## Implementation

### 1. Closed-form helper (test-local)

**File**: `crates/simbiguity-thermal/src/network.rs` (`#[cfg(test)] mod tests`)

Add `exact_radiative_cooling(t0, te, k, t) -> f64`. It inverts `k·t = F(T₀) − F(T)` by bisection on `[T_e, T₀]` (monotone, 200 iterations, so the result is deterministic). It sits beside the existing `exact_cooling` helper.

### 2. `radiating_block_cools_as_the_lumped_stefan_boltzmann_solution`

Build one mass (C = 1000 J/K, 1000 K) and a 300 K boundary joined by `LinkKind::Radiation { emissivity: 1.0, area: 0.01 }`. Step with dt = 1 s and compare T at 600 s, 1800 s and 3600 s against the closed form.

### 3. `radiative_cooling_converges_at_first_order`

Compute the error at t = 1800 s for dt = 2 s and dt = 1 s, and assert their ratio.

### 4. `radiating_block_in_near_vacuum_follows_the_cube_root_law`

Use a 3 K boundary and compare `T(1800 s)` against `T₀(1 + 3kT₀³t)^{−1/3}`.

### 5. `time_to_cool_to_500_k_matches_the_closed_form`

Step with dt = 1 s until T ≤ 500 K, and compare the crossing time (linearly interpolated between steps) with 4397.9 s.

Register the tests. Add them to the `proves` list of the thermal crate's radiation capability under `crates/simbiguity-thermal/capabilities/`, or add a radiative-transient capability file there.

## Reused existing code

- `ThermalNetwork::{new, add_mass, add_boundary, link, try_step, temperature}`
- `LinkKind::Radiation` and the `STEFAN_BOLTZMANN` constant from `crates/simbiguity-thermal/src/laws.rs`
- The structure of `exact_cooling` / `tea_after`, and the existing first-order convergence test

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `radiating_block_cools_as_the_lumped_stefan_boltzmann_solution` | 631.245 K | 0.05 K | required | T at 1800 s, dt = 1 s (Incropera Eq. 5.18) |
| `radiating_block_cools_as_the_lumped_stefan_boltzmann_solution` | 792.869 K | 0.05 K | required | T at 600 s, dt = 1 s |
| `radiating_block_cools_as_the_lumped_stefan_boltzmann_solution` | 527.799 K | 0.05 K | required | T at 3600 s, dt = 1 s |
| `radiating_block_in_near_vacuum_follows_the_cube_root_law` | 626.739 K | 0.05 K | required | T₀(1 + 3kT₀³t)^(−1/3) at 1800 s |
| `time_to_cool_to_500_k_matches_the_closed_form` | 4397.9 s | 2 s | required | interpolated 500 K crossing |
| `radiative_cooling_converges_at_first_order` | 2.0 | 0.15 | target | error(dt = 2 s) / error(dt = 1 s) |

## Scenarios to Demonstrate

- A 1000 K block radiating to a 300 K room, with the simulated curve over the closed-form curve (the test prints both at 600 s / 1800 s / 3600 s)
- The same block in near-vacuum following the cube-root law
- The step-size sweep (10 s, 5 s, 2 s, 1 s) showing the error halving with each halving of dt