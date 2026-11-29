---
title: "Round 5: rigid bodies that spin, roll and tip (never built in round 4)"
mode: backend
createdAt: "2026-11-29T18:38:48Z"
source: manual
dependsOn: ["round-5-green-again-authorised-render-budget-one-check-all-script-and-a-screenshot-test-that-compares-pixels"]
---

## Round-5 note: this plan was never built

In round 4, commit `2d25b7a` closed this plan as "already shipped", pointing at `bc04b76`, the physics-accuracy commit. None of it exists:
- no `RigidBody` type;
- no `crates/simbiguity-physics/src/rigid.rs` (new) or `rigid_tests.rs` (new);
- none of the named tests.

Build it from scratch.

**Budget authorisation.** The physics WASM is at 217,721 bytes, against a 218,000 budget in `site/pkg-budget.txt`. This plan authorises raising it to at most **240,000**, set to the measured size + 2%, with a `# reason: rigid bodies` line. Anything beyond that means the implementation is too large; trim it.

## Summary

The physics engine simulates point particles only. `Particle` (`crates/simbiguity-physics/src/world.rs:9`) has position and velocity, but no orientation, angular velocity or inertia. So it can't show anything that rolls, spins or tips.

This plan adds **3D rigid bodies** (spheres and boxes) with full rotational dynamics, and contacts against the ground with friction. Tests check classic results:
- rolling without slipping;
- the tennis-racket (intermediate-axis) instability;
- conservation of angular momentum.

## Key Decisions

**A separate `RigidBody` type.**
- Fields: mass, inverse inertia tensor (body frame), position, orientation `Quat`, linear and angular velocity.
- It lives in `World::bodies`, so particle code stays simple.
- Shapes: `Sphere { r }` and `Box { half_extents }`.

**Integration.**
- Symplectic Euler for linear motion.
- For rotation, integrate angular momentum in the world frame, and update orientation with q ← normalize(q + ½·dt·ω⊗q).
- Add the gyroscopic term so torque-free precession is right.
- Renormalise the quaternion every step.

**Contacts.**
- Sphere–ground and box–ground: test the box's 8 corners.
- Resolve with sequential impulses, including friction, at the contact point. Use r × J for the angular part.
- Body–body contacts are out of scope here. Leave a clear `NotSupported` error, not a silent pass-through.

## Implementation

### 1. Rigid body type and inertia

**File**: `crates/simbiguity-physics/src/rigid.rs` (new)

Inertia formulas:
- solid sphere: (2/5)·m·r²
- box: (m/12)·(b² + c²) and so on

Test: a box 1×2×3 m with m = 1 has I = diag(1.08333, 0.83333, 0.41667) ± 1e-5.

### 2. Integrator and ground contacts

**Files**:
- `crates/simbiguity-physics/src/rigid.rs`
- `world.rs`

Add the integrator, gyroscopic term and contact resolution described in Key Decisions.

### 3. Reference tests

**File**: `crates/simbiguity-physics/src/rigid_tests.rs` (new)

| Case | Expected |
|---|---|
| Torque-free box spinning about a random axis, 10 s, dt = 1e-3 | world angular momentum conserved to 1e-9 relative; kinetic energy to 1e-6 |
| Spin about the largest-inertia axis (+ 1e-3 perturbation) | stays within 1° of the axis for 20 s |
| Spin about the smallest-inertia axis | stays within 1° of the axis for 20 s |
| Spin about the intermediate axis (+ 1e-3 perturbation) | the axis flips (> 150° from start) at least once within 20 s: the tennis-racket effect |
| Solid sphere rolling down a 30° ramp, μ = 0.5 (the ramp is a tilted ground plane, or the ground with gravity tilted) | acceleration along the slope (5/7)·g·sin θ = 3.5036 m/s² ± 1%; contact-point slip speed < 1e-3 m/s |
| Same with μ = 0.05 (less than (2/7)·tan θ = 0.165) | it slips; acceleration g·(sin θ − μ cos θ) = 4.4802 m/s² ± 1% |
| Box resting on the ground, 10 s | rests still: \|v\| < 1e-6, no drift, no jitter > 1e-6 m |
| Box dropped corner-first from 1 m, e = 0.3 | comes to rest flat on a face (one axis within 1° of vertical) within 5 s |

### 4. View and bridge

**Files**:
- `crates/simbiguity-physics-view/src/lib.rs`
- `crates/simbiguity-physics-wasm/src/lib.rs`

1. Draw rigid bodies with their orientation (box and sphere meshes), plus an axis gizmo option.
2. Add presets `phys_new_tennis_racket`, `phys_new_rolling_ramp` and `phys_new_box_drop`, each with a bridge test.
3. Watch the physics WASM budget.

### 5. Capabilities

Add "Rigid bodies: rotation, rolling, tipping".

## Reused existing code

- `Quat`, `Mat4` and `Vec3` from `simbiguity-math`
- `Ground { restitution, friction }` and the impulse solver in `crates/simbiguity-physics/src/collide.rs`
- `PhysicsView` meshes (`Mesh::sphere`, `Mesh::cylinder`; add `Mesh::cuboid` in `simbiguity-render` if it doesn't exist)

## Reproduction Test

`box_inertia_tensor_matches_formula` fails to compile today, because there's no `RigidBody`.


## Acceptance rules (the whole build must meet these)

Each rule comes from a failure in rounds 1–4. Finalize may be deferred; that is the owner's choice. These rules still apply.

- **Commit only when green.** Run `sh scripts/check-all.sh` (added by the first round-5 plan) before every commit. If it exits non-zero, don't commit. In round 4, two plans committed with `build-site.sh` failing, and the dev server stopped starting.
- **Miss a number? Report it, don't move it.**
  - Keep the plan's value and tolerance.
  - Mark the test `#[ignore = "misses plan value: observed <x>"]`, or `test.skip` with the observed value in the message.
  - List it under NOT DELIVERED.
  - Changing an expected value, widening a tolerance, or swapping in different parameters than the plan's is not allowed. Round 4's oscillator tests used k = 1 and c = 0.1 instead of the plan's k = 100 and c = 0.2, with a ±20% band.
- **"Real WASM" means real WASM.** When a test is listed as running through the real engine, it must load the `.wasm` from `site/pkg/` and call it. Mocking the engine and asserting the mock's own values is not a test.
- **No hollow tests.** Forbidden:
  - tests that only check something "doesn't panic";
  - tests that only check a custom element registered;
  - asserting a constant;
  - an always-true condition;
  - an inequality where the plan gives a value and tolerance.
- **No fake output, placeholders, or console-only pages.** A page that only `console.log`s is not a demo. Also forbidden: "stub", "would go here", "wait", "We just verify", "remain stubs".
- **Never close a plan as "already shipped"** unless every file it creates exists and every test it names exists and passes. Round 4 closed the rigid-body plan this way with none of it built.
- **Don't loosen gates.** These are off limits:
  - coverage thresholds in `.codeyam/editor.json`;
  - `site/pkg-budget.txt` and `site/bench-budget.txt` (except where a plan explicitly authorises an amount);
  - lint levels and test tolerances.

  No empty or dummy commits.
- **Touch only what's listed.**
  - No changes to `rust-toolchain.toml`, `.gitignore`, or unnamed crates and demos.
  - No junk at the repo root.
- **Delivery ledger.**
  - The final commit body lists every Implementation section and named test, as DELIVERED (with the test name) or NOT DELIVERED (with the reason).
  - If anything is NOT DELIVERED, say so in the plan's completion summary. Never write "deferred by the user" unless the user said so.
- **Capabilities.** New capabilities go in `capabilities.toml`, with `proves` entries naming real, passing tests.