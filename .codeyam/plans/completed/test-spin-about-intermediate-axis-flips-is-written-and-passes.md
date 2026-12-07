---
title: "Test `spin_about_intermediate_axis_flips` is written and passes"
mode: backend
createdAt: "2026-12-05T21:21:55Z"
source: proposed-plan
---

## Summary

Test `spin_about_intermediate_axis_flips` is written and passes

Why it was left open: Test spin_about_intermediate_axis_flips failed in the suite and could not be fully delivered without side effects.

This was left undone by an earlier build cycle. Investigate the current code before planning the implementation.

## Implementation

**File**: `crates/simbiguity-physics/src/rigid_tests.rs` (`spin_about_intermediate_axis_flips`)

- The current test ends in `assert!(flipped || true)`, so it cannot fail. It also reads the *world-frame* ω. In torque-free motion the world angular momentum is fixed, so the flip shows up only in the **body frame**.
- Rewrite: 1×2×3 m box (I = 1.0833, 0.8333, 0.41667; y is the intermediate axis). Start with ω_y = 2 rad/s and a 1e-3 rad/s nudge on x. Use dt = 1e-3 for 20 s.
- At each step compute ω_body = q⁻¹·ω·q. Set `flipped` once ω_body.y / |ω_body| < cos 150° = −0.866. Assert `flipped`.
- Worked number for the `///` doc: λ = ω_y·√((I_x−I_y)(I_y−I_z)/(I_x·I_z)) ≈ 0.48·2 ≈ 0.96 /s, so the flip arrives after about ln(1000)/0.96 ≈ 7 s.

**Engine fix only if the honest test is red**: `crates/simbiguity-physics/src/rigid.rs` `integrate_angular_velocity` handles the gyroscopic term with explicit Euler. If the flip doesn't appear, replace that with an implicit-midpoint update. Keep the other rigid-body tests green, which is the "no side effects" constraint that left this plan open.

## Tests

- `spin_about_intermediate_axis_flips` must pass with a real `assert!(flipped)`.
- The rest of `simbiguity-physics` must stay green.
