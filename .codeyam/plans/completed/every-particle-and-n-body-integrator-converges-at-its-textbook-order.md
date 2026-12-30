---
title: "Every particle and n-body integrator converges at its textbook order"
mode: backend
createdAt: "2026-12-29T23:18:31Z"
source: manual
---

## Summary

Every physics engine moves objects forward in small time steps, and a correct stepping method has a known "order": halve the step and the error should drop by 2× (first order), 4× (second order), or 16× (fourth order). The repo names its integrators by order in doc comments: Velocity Verlet is "second-order accurate" in `crates/simbiguity-physics/src/integrate.rs`, and Yoshida is "fourth-order" in `crates/simbiguity-orbits/src/integrate.rs`. But no test anywhere measures an observed order of convergence. The existing checks look at one step size each (`spring_period`, `yoshida_energy_drift_solar_system`, `rk4_energy_drifts_secularly`). A Verlet that quietly drops to first order, for example through a force evaluated at a stale position, would pass all of them. This plan adds observed-order tests for every particle and n-body integrator against exact solutions, and fixes any integrator that misses its order.

## Key Decisions

- **Measure order against an exact solution, not against a finer run.** For particles, use the undamped spring from `spring_period` (k = 4 N/m, m = 1 kg, exact `x(t) = 2 cos 2t`). For orbits, use an eccentric (e = 0.5) two-body Kepler orbit, propagated exactly by `propagate_universal`. Error is the position error at a fixed end time T.
- **Observed order = log2(error(dt) / error(dt/2)), over three halvings.** Take the median of the three ratios. Pick the step range so errors stay well above round-off and below the non-asymptotic regime. Pick it at execution by printing the error table first. Fourth-order methods reach round-off quickly.
- **Expected orders:** Physics `ExplicitEuler` = 1, `SymplecticEuler` = 1, `VelocityVerlet` = 2. Orbits `Leapfrog` = 2, `Yoshida4` = 4, `Rk4` = 4. `WisdomHolman` is exact for a pure two-body orbit, so its row asserts round-off-level error instead of an order. Each order is a mathematical fact, so the rows are `required`, with ±0.15 for measurement noise.
- **Two crates, one concern.** Both tests answer the same question ("does each integrator converge at the order its doc comment claims?") with the same helper shape. They touch only test modules unless an integrator is wrong.
- **If an order misses, fix the integrator, not the expectation.** The doc comments state the contract. The test enforces it.

## Implementation

### 1. Particle integrator order test

**File**: `crates/simbiguity-physics/src/world_tests.rs`

Add `each_particle_integrator_converges_at_its_order`. Build the spring world for each `Integrator` variant (setting `World::integrator`) and step to T = π s at dt = 1/60, 1/120, 1/240 and 1/480. Compute the error against `2 cos 2t` and assert the median observed order. Print the error table so the test doubles as a worked example on the status page.

### 2. N-body integrator order test

**File**: `crates/simbiguity-orbits/tests/acceptance.rs`

Add `each_nbody_integrator_converges_at_its_order`. Use a Sun plus a test particle on an e = 0.5 orbit, for one orbital period, with `System::set_integrator` for each variant. Compare against `propagate_universal` from the same initial state. Wisdom–Holman gets its own assertion of near round-off error.

### 3. Energy-error order (secondary)

**File**: `crates/simbiguity-orbits/tests/acceptance.rs`

Add `symplectic_energy_error_scales_with_order`. For the symplectic methods, the bounded energy-error amplitude over 10 periods scales as dt^p. Assert the observed exponent for Leapfrog (2) and Yoshida4 (4). This catches a composition-coefficient error that a position check at one end time could hide.

### 4. Fix any integrator that misses

**File**: `crates/simbiguity-physics/src/world_integrate.rs`

If a physics order is low, check the order of force recomputation around `velocity_verlet_step_v_half` and `velocity_verlet_step_v_final` (in `crates/simbiguity-physics/src/integrate.rs`). For orbits, check `step_system` and the Yoshida coefficients in `crates/simbiguity-orbits/src/integrate.rs`. The existing tests (`spring_period`, `pendulum_energy_is_conserved_by_verlet`, `yoshida_energy_drift_solar_system`) stay green at their current tolerances.

### 5. Model cards

**File**: `crates/simbiguity-physics/capabilities/integrators.toml`

Record the measured orders in this card and in `crates/simbiguity-orbits/capabilities/symplectic-nbody.toml`.

## Reused existing code

- The `spring_period` set-up in `crates/simbiguity-physics/src/world_tests.rs`; the `Integrator` enum in `crates/simbiguity-physics/src/integrate.rs`
- `propagate_universal` in `crates/simbiguity-orbits/src/universal.rs`; the `Integrator` enum and `System::set_integrator` in `crates/simbiguity-orbits`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `each_particle_integrator_converges_at_its_order` | 1.0 | ±0.15 | required | ExplicitEuler observed order |
| `each_particle_integrator_converges_at_its_order` | 1.0 | ±0.15 | required | SymplecticEuler observed order |
| `each_particle_integrator_converges_at_its_order` | 2.0 | ±0.15 | required | VelocityVerlet observed order |
| `each_nbody_integrator_converges_at_its_order` | 2.0 | ±0.15 | required | Leapfrog observed order, e = 0.5 Kepler |
| `each_nbody_integrator_converges_at_its_order` | 4.0 | ±0.15 | required | Yoshida4 observed order |
| `each_nbody_integrator_converges_at_its_order` | 4.0 | ±0.15 | required | Rk4 observed order |
| `each_nbody_integrator_converges_at_its_order` | ≤ 1e-9 | — | required | Wisdom–Holman relative position error, pure two-body |
| `symplectic_energy_error_scales_with_order` | 4.0 | ±0.3 | target | Yoshida4 energy-error exponent |

## Scenarios to Demonstrate

- The error-vs-dt table for each integrator (log–log slopes of 1, 2 and 4)
- The eccentric orbit, where low-order methods visibly lag at periapsis