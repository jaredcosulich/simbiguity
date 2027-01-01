---
title: "A box spun near its intermediate axis flips every 6.892 s, the Landau elliptic-function period, while conserving energy and angular momentum"
mode: backend
createdAt: "2027-01-01T00:32:53Z"
source: manual
---

## Summary

The rigid-body engine integrates torque-free spin with implicit midpoint (`crates/simbiguity-physics/src/rigid/gyro.rs`). Its tennis-racket test, `spin_about_intermediate_axis_flips` (`crates/simbiguity-physics/src/rigid_tests.rs`), only checks that a box spun about its intermediate axis flips *at some point within 20 s*. Its comment estimates the flip time as "roughly ln(1000)/0.96 ≈ 7 s" from linear growth. The motion actually has an exact closed form. Euler's equations for a free asymmetric top are solved by Jacobi elliptic functions (Landau & Lifshitz, *Mechanics*, 3rd ed., §37). With principal moments I₁ < I₂ < I₃, angular momentum M and energy E, in the case M² > 2E·I₂:

```text
s  = √((I₃ − I₂)(M² − 2E I₁) / (I₁ I₂ I₃))
k² = (I₂ − I₁)(2E I₃ − M²) / ((I₃ − I₂)(M² − 2E I₁))
ω₂(t) ∝ sn(s·t, k)   →   period T = 4 K(k) / s,   ω₂ changes sign every T/2
```

In the other case (M² < 2E·I₂), the roles of I₁ and I₃ are swapped. Here K is the complete elliptic integral of the first kind, which the repo already evaluates by AGM (`agm` in `crates/simbiguity-physics/src/escapement.rs`). So the time between flips is an exact number, not an estimate:

- **The test box** (1 × 2 × 3 m, 1 kg: I = (1.08333, 0.83333, 0.41667)) spun at ω = (0.2, 2.0, 0) rad/s: k² = 0.979624, **flip interval T/2 = 6.89187 s**, first sign change of the body-frame ω_y at **T/4 = 3.44593 s**.
- **The same box** with a ten-times-smaller nudge ω = (0.02, 2.0, 0): k² = 0.999792, **flip interval 11.70945 s**. A tenth of the nudge adds a fixed ln(10)-type increment to the time between flips, the separatrix signature that no linear estimate gets right.
- **The physics demo's tennis-racket scene** (`setup_tennis_racket` in `crates/simbiguity-physics/src/world_scenes.rs`: 2 × 6 × 0.4 m box, ω = (10, 0.1, 0.1)): k² = 0.9999835, **flip interval 1.603897 s**.

All three were computed while writing this plan by the closed form, and checked by an independent RK4 integration at dt = 2e-5 s that agrees to all six printed digits.

## Investigation

- **Implicit midpoint should be nearly exact.** It preserves every quadratic invariant of the flow. For Euler's equations both 2E = Σ Iᵢωᵢ² and M² = Σ (Iᵢωᵢ)² are quadratic, so the integrator should hold E and M to the Newton tolerance (`GYRO_NEWTON_STEPS = 16`). The only remaining error is O(h²) phase drift in the period. This plan pins that claim, which no test checks today.
- **Body frame.** The existing test reads `ω_body = q⁻¹ · ω · q` (`b.orientation.conjugate().rotate(b.angular_velocity)`). The new tests do the same and record the times of sign changes of the intermediate-axis component, interpolated linearly between steps.
- **Which component flips.** In the M² > 2E·I₂ case, ω₂ (intermediate) follows sn and changes sign every 2K/s. ω₁ follows cn and ω₃ follows dn, which never changes sign. The reference helper picks the case from the initial state, so the test never has to guess.
- **Existing coverage stays.** `spin_about_intermediate_axis_flips` keeps its assertion. The new tests sit beside it in `rigid_tests.rs`, or in `crates/simbiguity-physics/src/rigid_body_tests.rs` if `rigid_tests.rs` would pass its size budget.

## Key Decisions

- **Reference in the test crate, AGM reused.** `free_top_flip_interval(inertia: [f64; 3], omega_body: [f64; 3]) -> f64` sorts the axes, picks the case and returns 2K(k)/s. It evaluates K through the existing `agm`. If `agm` is private to `escapement.rs`, it moves to `simbiguity_math` with its existing tests rather than being copied. The helper's unit tests cover the limits: an almost-pure spin about the smallest or largest axis gives k → 0 and T → 2π/(the linear wobble rate), and k → 1 gives T → ∞.
- **Period rows are `required` at ±0.5%.** A free top that flips at the wrong rate is simply wrong physics, and ±0.5% leaves room for O(h²) drift at dt = 1e-3 over five flips. The ±0.05% row is `target`, to find out how close implicit midpoint really gets.
- **Invariants are measured, not assumed.** |M| (world frame) and E must stay within 1e-9 relative over five flips. If they do not, the implicit solve is not converging and that is a bug to fix, not a tolerance to widen.
- **No tolerance on the existing test changes.**

## Implementation

### 1. Reference helper

**File**: `crates/simbiguity-physics/src/rigid_tests.rs` (helper in the test module), or `simbiguity_math` if `agm` moves

This is `free_top_flip_interval` and `free_top_first_flip_time`, with unit tests. `free_top_first_flip_time` is the time from the starting state to the first zero of sn. It uses the incomplete elliptic integral F(φ₀, k) of the starting phase, and equals T/4 when the start has ω₁ = 0, as all three cases here do.

### 2. Acceptance tests

**File**: `crates/simbiguity-physics/src/rigid_tests.rs`

These are the tests in Acceptance Values. Each steps one `RigidBody::new_box` through `step_rigid_bodies(&mut [b], 1e-3)` for five flip intervals and records body-frame sign-change times.

### 3. Demo readout

**Files**: `crates/simbiguity-physics-wasm/src/presets.rs`, `site/demos/physics/`

The physics demo's tennis-racket preset gains a readout "flips every 1.60 s (Landau: 1.604 s)", computed live from the last two flips beside the closed form. An `it()` case pins that the readout appears on that preset.

## Reused existing code

- `RigidBody::new_box`, `step_rigid_bodies` (`crates/simbiguity-physics/src/integrate.rs`), `implicit_gyroscopic` (`crates/simbiguity-physics/src/rigid/gyro.rs`)
- `agm` (`crates/simbiguity-physics/src/escapement.rs`), already used for the pendulum's elliptic-integral period
- `World::setup_tennis_racket` (`crates/simbiguity-physics/src/world_scenes.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `tennis_racket_flip_interval_matches_landau` | 6.89187 | ±0.5% | required | s; 1×2×3 box, ω = (0.2, 2, 0), mean of 4 intervals, dt = 1e-3 |
| `tennis_racket_flip_interval_matches_landau` | 6.89187 | ±0.05% | target | same run, the tight band |
| `tennis_racket_first_flip_time_matches_landau` | 3.44593 | ±0.5% | required | s; first ω_y sign change, T/4 |
| `tennis_racket_small_nudge_flip_interval_matches_landau` | 11.70945 | ±0.5% | target | s; ω = (0.02, 2, 0), near the separatrix |
| `demo_tennis_racket_flip_interval_matches_landau` | 1.603897 | ±0.5% | target | s; `setup_tennis_racket` body, ω = (10, 0.1, 0.1) |
| `free_spin_conserves_energy_and_angular_momentum` | 0 | 1e-9 relative | required | drift in E and world-frame \|M\| over 5 flips |

## Scenarios to Demonstrate

- The physics demo's tennis-racket box flipping every 1.60 s, with Landau's 1.604 s shown beside the live count
- The 1 × 2 × 3 box with a 0.2 rad/s nudge (flips every 6.9 s) beside the same box with a 0.02 rad/s nudge (11.7 s), showing how the wait grows only logarithmically as the nudge shrinks