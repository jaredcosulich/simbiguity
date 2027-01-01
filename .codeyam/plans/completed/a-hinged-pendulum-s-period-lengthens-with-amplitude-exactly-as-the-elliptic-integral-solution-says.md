---
title: "A hinged pendulum's period lengthens with amplitude exactly as the elliptic-integral solution says"
mode: backend
createdAt: "2026-12-30T21:03:21Z"
source: manual
---

## Summary

The mechanisms demo's clockwork and the physics sandbox swing rigid bodies on hinge joints. The physics crate's only pendulum-period check, `hinged_rod_pendulum_period` in `crates/simbiguity-physics/src/joints_tests.rs`, releases the rod at 5°, where the small-angle formula holds. A real pendulum slows as its swing widens, which is the "circular error" clockmakers fought. For any rigid pendulum released from rest at amplitude θ₀, the exact period is **T = T₀·(2/π)·K(sin(θ₀/2))**, where K is the complete elliptic integral of the first kind (Landau & Lifshitz, *Mechanics* §11; Baker & Blackburn, *The Pendulum*, ch. 2). The ratio T/T₀ is 1.01741 at 30°, 1.18034 at 90° and 1.76220 at 150°. This plan pins the hinge solver to those ratios, which also proves the joint solver does not bleed energy at large swings.

## Key Decisions

- **Use the same uniform-rod rig as the existing test**, with T₀ = 2π√(2L/3g) and only the release angle changed, so a miss points at the hinge solver, not at the test geometry.
- **Compute K with the arithmetic–geometric mean**, K(k) = π / (2·AGM(1, √(1 − k²))), as a test-local helper. It converges to round-off in about six iterations and needs no new dependency. A second user would justify moving it to `simbiguity-math`; this plan does not.
- **Time the swing from interpolated downward crossings over 20 s at the production DT = 1/60 s.** The 150° row gets a wider tolerance, because near-inverted swings are the hardest case for an XPBD hinge at 60 Hz. If it misses, report the measured ratio, and investigate substeps before widening anything.
- **Energy drift is pinned alongside**, because an amplitude that decays in a damped solver shortens the period and would hide the effect.

## Implementation

### 1. Large-amplitude period tests

**File**: `crates/simbiguity-physics/src/joints_tests.rs`

Factor the rod-building and crossing-timing body of `hinged_rod_pendulum_period` into a local `rod_period(theta0_deg)` returning (period, peak amplitude after 20 s), and keep the 5° test on it. Add:

- `hinged_rod_period_at_30_degrees`, `hinged_rod_period_at_90_degrees`, `hinged_rod_period_at_150_degrees`: measured T/T₀ against (2/π)·K(sin(θ₀/2)).
- `hinged_rod_keeps_its_amplitude_at_90_degrees`: the final swing amplitude stays within 1° of 90° after 20 s with no damping.

### 2. Clock readout uses the exact period

**File**: `crates/simbiguity-physics/src/escapement.rs`

Add `pendulum_period_at_amplitude(length, g, amplitude_rad)` beside `pendulum_period`, so the clockwork demo can show how many seconds a day a wider swing loses. Unit-test that it reduces to `pendulum_period` as the amplitude goes to 0.

## Reused existing code

- `World`, `RigidBody::new_box`, `Joint::hinge`, and the constants `DT` / `SECOND` from `crates/simbiguity-physics/src/joints_tests.rs`
- `pendulum_period` from `crates/simbiguity-physics/src/escapement.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `hinged_rod_period_at_30_degrees` | 1.01741 | ±0.3% | required | T/T₀ = (2/π)·K(sin 15°) |
| `hinged_rod_period_at_90_degrees` | 1.18034 | ±0.5% | required | (2/π)·K(sin 45°) |
| `hinged_rod_period_at_150_degrees` | 1.76220 | ±1% | required | (2/π)·K(sin 75°) |
| `hinged_rod_keeps_its_amplitude_at_90_degrees` | 90 | ±1 | required | degrees after 20 s, undamped |

## Scenarios to Demonstrate

- Mechanisms demo clock at a 5° swing: the readout says it keeps time.
- The same clock pushed to a 30° swing: the readout shows it losing about 25 minutes a day (1.74% slow).