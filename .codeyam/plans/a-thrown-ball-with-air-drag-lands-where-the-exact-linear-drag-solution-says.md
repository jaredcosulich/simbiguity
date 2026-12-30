---
title: "A thrown ball with air drag lands where the exact linear-drag solution says"
mode: backend
createdAt: "2026-12-30T04:45:11Z"
source: manual
---

## Summary

A ball thrown through air that slows it in proportion to its speed should land exactly where the textbook linear-drag solution says, but nothing in the physics engine checks a projectile with drag. `World::add_drag` (in `crates/simbiguity-physics/src/world_forces.rs`) applies `F = −c·v`, and the only drag tests (`test_add_drag`, `test_apply_drags` in `crates/simbiguity-physics/src/oscillator_tests.rs`) check one force value, not a trajectory. The drag-free `projectile_range` test in `crates/simbiguity-physics/src/world_tests.rs` also says "interpolating zero crossing gives range 20.387 m to 1e-3" and then runs 65 more steps without asserting anything, so the range is never checked. Linear drag has an exact closed form: with `k = c/m`, `x(t) = (vx0/k)(1 − e^(−kt))` and `y(t) = ((vy0 + g/k)/k)(1 − e^(−kt)) − g·t/k`. This plan pins the engine to it. It also turns the drag-free range comment into a real assertion.

## Key Decisions

- **Linear drag only, because that is the force the engine has.** Quadratic drag (`F ∝ v²`) is not implemented, and a 2D quadratic-drag trajectory has no closed form. Adding a new force is a feature, not an accuracy check, so it stays out of scope.
- **Reference case:** m = 1 kg, c = 0.1 kg/s (k = 0.1 /s), v0 = (10, 10) m/s, g = 9.81 m/s². Computed from the closed form: x(1 s) = 9.516258 m, y(1 s) = 4.770751 m, apex 4.774960 m at t = 0.970694 s, landing at t = 1.973844 s, range 17.912495 m. A ball dropped from rest reaches −93.2159 m/s after 30 s (terminal speed g/k = 98.1 m/s).
- **The velocity Verlet default evaluates drag at the half-step velocity** (`world_integrate.rs`: `velocity_verlet_step_v_half`, then `apply_forces`, then `velocity_verlet_step_v_final`). For a velocity-dependent force this can be only first-order accurate. The plan measures the observed order over three dt halvings. If it is about 1, the fix treats the linear drag term implicitly (trapezoidal) in the final half-kick, `v = (v_half + (F_other/m)·dt/2) / (1 + k·dt/2)`. That is second order and unconditionally stable for any `c`. Every existing damped-oscillator test (`free_decay_envelope_after_10s`, `damped_period`, `critical_damping_no_overshoot`, the driven cases) must stay green with its current tolerance.
- **No tolerance is loosened.** If a check is red, the integrator changes, not the expected value.

## Implementation

### 1. Exact linear-drag trajectory tests

**New file**: `crates/simbiguity-physics/src/drag_tests.rs`, registered as `#[cfg(test)] mod drag_tests;` beside `oscillator_tests` in `crates/simbiguity-physics/src/lib.rs`

- `linear_drag_projectile_matches_closed_form`: the reference case at dt = 1/240 s. Compare position and velocity against the closed form at t = 0.5, 1.0 and 1.5 s.
- `linear_drag_projectile_range`: step until y < 0, then find the crossing by quadratic interpolation through the last three samples. Compare it with 17.912495 m.
- `linear_drag_fall_approaches_terminal_velocity`: start at rest, run 30 s, and check `vy = −(g/k)(1 − e^(−kt))`.
- `linear_drag_trajectory_order`: errors at t = 1.5 s for dt = 1/60, 1/120, 1/240 and 1/480. Use the observed-order helper style that already exists in `world_tests.rs` (`observed_order_from_halvings`): the median of three log2 ratios.

### 2. Make the drag-free range assertion real

**File**: `crates/simbiguity-physics/src/world_tests.rs`

In `projectile_range`, replace the trailing un-asserted loop with the crossing interpolation and assert range = 2·vx0·vy0/g = 20.387360 m.

### 3. Fix the half-kick only if the order test says so

**File**: `crates/simbiguity-physics/src/world_integrate.rs` (and `crates/simbiguity-physics/src/integrate.rs` if the kick helpers live there)

If `linear_drag_trajectory_order` measures about 1, apply the implicit-drag final half-kick described above, for `VelocityVerlet` only. Symplectic and explicit Euler keep their textbook first order.

## Reused existing code

- `World::add_drag`, `World::apply_drags` in `crates/simbiguity-physics/src/world_forces.rs`
- `observed_order_from_halvings` in `crates/simbiguity-physics/src/world_tests.rs`
- `Integrator` in `crates/simbiguity-physics/src/integrate.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `linear_drag_projectile_matches_closed_form` | 9.516258 | ±1e-3 | required | x at t = 1 s, m, dt = 1/240 |
| `linear_drag_projectile_matches_closed_form` | 4.770751 | ±1e-3 | required | y at t = 1 s, m |
| `linear_drag_projectile_range` | 17.912495 | ±5e-3 | required | landing x, m |
| `linear_drag_fall_approaches_terminal_velocity` | -93.2159 | ±0.01 | required | vy after 30 s from rest, m/s |
| `projectile_range` | 20.387360 | ±1e-3 | required | drag-free range, m |
| `linear_drag_trajectory_order` | 2.0 | ±0.15 | target | observed order, velocity Verlet with drag |

## Scenarios to Demonstrate

- The reference throw with and without drag, landing at 17.91 m versus 20.39 m
- A dropped ball approaching its 98.1 m/s terminal speed
- The error table across four time steps, showing the observed order