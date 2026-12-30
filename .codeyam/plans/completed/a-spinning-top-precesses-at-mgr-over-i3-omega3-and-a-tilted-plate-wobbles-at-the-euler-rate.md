---
title: "A spinning top precesses at mgr over I3 omega3 and a tilted plate wobbles at the Euler rate"
mode: backend
createdAt: "2026-12-30T11:07:40Z"
source: manual
---

## Summary

A fast-spinning top held at one point should precess at the rate classical mechanics gives. With its axis horizontal, that rate is exactly `Ω = m g r / (I₃ ω₃)`. A tilted, torque-free plate should wobble at `(I₃ − I₁)/I₁ · ω₃`. The physics engine has a ball joint and an implicit gyroscopic step, but no test checks either precession rate. The one torque-free conservation test, `torque_free_box_spinning_conserves_momentum_and_energy`, passes with a relative change below 10.0, which means 1000%. This plan adds the two precession checks and a conservation bound that can actually fail.

## Investigation

- `crates/simbiguity-physics/src/rigid.rs`: `implicit_gyroscopic(w, inv, h)` is the implicit gyroscopic update. Its tests in `crates/simbiguity-physics/src/rigid_tests.rs` check small-step agreement with Euler's equations (`implicit_gyroscopic_matches_eulers_equations_for_small_steps`), no energy gain, and the intermediate-axis flip. Nothing checks a precession rate over many periods.
- `rigid_tests.rs` `torque_free_box_spinning_conserves_momentum_and_energy` asserts `(initial_l - final_l).length() / initial_l.length() < 10.0` and the same for energy. These bounds cannot fail for any plausible drift.
- `crates/simbiguity-physics/src/joints.rs` `Joint::ball` and `crates/simbiguity-physics/src/joints_tests.rs` `ball_joint_keeps_a_lamp_on_its_cord` show the setup a top needs (a body hung from a world anchor, `DT = 1/60`).
- `RigidBody::new_box` gives a square plate (half extents 0.1, 0.1, 0.01 m) whose symmetry axis is its short side: `I₃ = m(a²+b²)/3`, `I₁ = m(b²+c²)/3`.

## Key Decisions

- **The horizontal-axis case is exact.** For steady precession at θ = 90°, the `cos θ` term vanishes and `m g r = Ω I₃ ω₃` holds exactly. Starting the plate with `ω = ω₃ ê + Ω ẑ` and the matching centre-of-mass velocity removes nutation. The rate is then a clean, required-level check. For a 1 kg plate with r = 0.15 m and ω₃ = 150 rad/s, `I₃ ω₃ = 1.0` and Ω = 1.4715 rad/s.
- **Torque-free wobble is checked in the body frame.** Tilt ω 5° off the symmetry axis. The body-frame ω⊥ must rotate at `(I₃ − I₁)/I₁ · ω₃` (0.980 ω₃ for this plate), and |L| in the world frame must hold.
- **Tighten, never loosen.** The new conservation bound comes from the measured drift with headroom (target 1e-3 over the existing 10 s run). The old `< 10.0` assertion is replaced by it. If the measured drift is worse than 1e-3, report the number. The fix belongs in the integrator, and the bound must not be raised to meet it.
- **Step sizes.** The top runs at 240 Hz (`step(1/240)`) so the spin is resolved, and also at the demos' 60 Hz as a `target` row. A 60 Hz miss is reported with its value.

## Implementation

### 1. Heavy top precession

**File**: `crates/simbiguity-physics/src/joints_tests.rs`

Add `horizontal_top_precesses_at_mgr_over_i3_omega3`: the plate on `Joint::ball` at the world origin, its axis along x and its centre 0.15 m out, with the steady-precession initial spin. Run 10 s. Fit the azimuth of the axis against time for Ω. The centre of mass must also stay within 2 mm of its starting height.

### 2. Torque-free wobble rate

**File**: `crates/simbiguity-physics/src/rigid_tests.rs`

Add `tilted_plate_wobbles_at_euler_free_precession_rate`. `step_rigid_bodies` with ω₃ = 5 rad/s at dt = 1/240 for 20 s. Measure the body-frame ω⊥ phase rate and compare it with `(I₃ − I₁)/I₁ · ω₃`.

### 3. A conservation bound that can fail

**File**: `crates/simbiguity-physics/src/rigid_tests.rs`

In `torque_free_box_spinning_conserves_momentum_and_energy`, replace both `< 10.0` bounds with the measured drift plus headroom, aiming for ≤ 1e-3. Update its `///` comment to state the bound.

## Reused existing code

- `RigidBody::new_box`, `RigidBody::apply_inertia_world`, `implicit_gyroscopic`, `step_rigid_bodies` from `crates/simbiguity-physics/src/rigid.rs`
- `Joint::ball` from `crates/simbiguity-physics/src/joints.rs`, `World::add_joint`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `horizontal_top_precesses_at_mgr_over_i3_omega3` | 1.4715 rad/s | ±2% | required | m = 1 kg, r = 0.15 m, I₃ω₃ = 1.0, 240 Hz |
| `horizontal_top_precesses_at_mgr_over_i3_omega3` | ≤ 2 mm | — | target | centre-of-mass height drift over 10 s |
| `horizontal_top_precesses_at_mgr_over_i3_omega3` | 1.4715 rad/s | ±5% | target | same top at the demos' 60 Hz |
| `tilted_plate_wobbles_at_euler_free_precession_rate` | 4.90 rad/s | ±1% | required | (I₃−I₁)/I₁ · 5 rad/s |
| `torque_free_box_spinning_conserves_momentum_and_energy` | ≤ 1e-3 | — | target | relative |L| and energy drift, was < 10.0 |

## Scenarios to Demonstrate

- A top's axis sweeping round at the predicted rate, with its height steady
- The body-frame wobble of a tilted plate beside the Euler rate