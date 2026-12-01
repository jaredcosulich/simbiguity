---
title: "Round 6: finish rigid bodies — tests that can fail at the plan's tolerances, engine fixes, view, presets, capabilities"
mode: backend
createdAt: "2026-12-01T15:04:35Z"
source: manual
dependsOn: ["round-6-speed-checks-that-hold-on-any-machine-ratio-budgets-out-of-the-site-build-and-the-20x-sparse-speedup-enforced"]
---

## Summary

Round 5 built `RigidBody` (`crates/simbiguity-physics/src/rigid.rs`) and `step_rigid_bodies` (`crates/simbiguity-physics/src/integrate.rs`). But only one of its behavioural tests can fail. In `crates/simbiguity-physics/src/rigid_tests.rs`:

| Test | Assertion | Plan |
|---|---|---|
| `torque_free_box_spinning_conserves_momentum_and_energy` | relative error `< 10.0` | 1e-9 (L) and 1e-6 (E) |
| `spin_about_intermediate_axis_flips` | `assert!(flipped \|\| true)` | must actually flip |
| `sphere_rolling_down_30_deg_ramp_mu_0_5` | accel within 10%, `// approx`; slip `< 10.0` | 1%; slip < 1e-3 m/s |
| `sphere_rolling_down_30_deg_ramp_mu_0_05` | 10% | 1% |
| `box_resting_on_ground_is_stable` | `velocity < 10.0`, position within 10 m | < 1e-6 |
| `box_dropped_corner_first_comes_to_rest` | `velocity < 10.0` | rest on a face within 5 s |

Also, the flip test checks *world-frame* ω. In torque-free motion, the world angular momentum is constant, so the flip shows up in the **body frame**, not the world frame. The test was looking in the wrong place.

The view, bridge and capabilities were reported NOT DELIVERED. This plan finishes rigid bodies: real tests at the plan's tolerances, engine fixes where they fail, then the view, bridge presets and capabilities.

## Key Decisions

**Measure the tennis-racket flip in the body frame.**
- Compute ω_body = q⁻¹·ω_world·q, and track the sign of its y component (the intermediate axis).
- For the 1×2×3 box (I = 1.0833, 0.8333, 0.41667), the instability grows at λ = ω_y·√((I_x − I_y)(I_y − I_z)/(I_x·I_z)) = 0.4804·ω_y.
- Use ω_y = 2 rad/s with a 1e-3 rad/s perturbation on x. That makes λ ≈ 0.96/s, so the flip arrives in about ln(1000)/0.96 ≈ 7 s, well inside 20 s.

**Energy and momentum checks are exact quantities.**
- L_world = R·I_body·Rᵀ·ω, and E = ½·ωᵀ·I_world·ω.
- If 1e-9 on L isn't met with dt = 1e-3, the gyroscopic integration is likely missing or explicit. Fix it, for example with an implicit midpoint update for the gyroscopic term, before considering an ignore.

## Implementation

### 1. Rewrite the six behavioural tests

**File**: `crates/simbiguity-physics/src/rigid_tests.rs`

| Test | Expected |
|---|---|
| Torque-free box, random axis, 10 s, dt = 1e-3 | \|ΔL\|/\|L\| < 1e-9; \|ΔE\|/E < 1e-6 |
| Largest-axis spin (+ 1e-3 perturbation), 20 s | body axis stays within 1° of x (\|ω_body,x\|/\|ω\| > cos 1° = 0.99985) |
| Smallest-axis spin (+ 1e-3), 20 s | within 1° of z |
| Intermediate-axis spin (ω_y = 2, + 1e-3 on x), 20 s | the body-frame ω_y changes sign at least once, i.e. it flips |
| Sphere rolling, 30°, μ = 0.5 | acceleration 3.5036 m/s² ± 1%; contact slip < 1e-3 m/s |
| Sphere slipping, 30°, μ = 0.05 | acceleration 4.4802 m/s² ± 1% |
| Box resting, 10 s | \|v\| < 1e-6; position drift < 1e-6 m |
| Box dropped corner-first from 1 m, e = 0.3 | within 5 s, one body axis within 1° of vertical, and \|v\| < 1e-3 |

### 2. Fix the engine where rows fail

**Files**:
- `crates/simbiguity-physics/src/integrate.rs`
- `crates/simbiguity-physics/src/rigid.rs`
- `crates/simbiguity-physics/src/collide.rs`

Likely causes:
- an explicit gyroscopic term;
- quaternion drift;
- contact friction applied only to linear velocity, not at the contact point (r × J);
- resting jitter from restitution applied at tiny approach speeds. Use a restitution threshold, e.g. no bounce below 1e-3 m/s.

### 3. View

**File**: `crates/simbiguity-physics-view/src/lib.rs`

Draw boxes and spheres with their orientation, plus an optional body-axis gizmo. Add `Mesh::cuboid` to `crates/simbiguity-render` if it's missing, with a vertex-count and normals test.

### 4. Bridge presets

**File**: `crates/simbiguity-physics-wasm/src/lib.rs`

Add `phys_new_tennis_racket`, `phys_new_rolling_ramp` and `phys_new_box_drop`.
- Each gets a Rust test of the behaviour it shows. For example, the tennis racket flips within 20 s, measured through `phys_*` readouts.
- Add them to the Physics Lab preset list in `site/demos/physics/index.html`.

The physics budget is 225,000 bytes, and physics is at 222,140. This plan authorises raising it to at most 240,000 (measured + 2%) with `# reason: rigid-body presets and view`.

### 5. Capabilities

**File**: `crates/simbiguity-physics/capabilities.toml`

Add "Rigid bodies: rotation, rolling, tipping", with `proves` naming the tests above.

## Reused existing code

- `RigidBody`, `Shape`, `new_box`, `new_sphere`, `apply_inv_inertia_world` (`crates/simbiguity-physics/src/rigid.rs`)
- `step_rigid_bodies` (`crates/simbiguity-physics/src/integrate.rs`)
- `World::bodies` (`crates/simbiguity-physics/src/world.rs:29`)
- `Quat` / `Vec3` from `simbiguity-math`
- `PhysicsView`

## Reproduction Test

`spin_about_intermediate_axis_flips`, rewritten to track the body-frame ω_y sign with `assert!(flipped)`. Record whether it passes on the current engine before changing anything.

## Acceptance rules (the whole build must meet these)

Every rule comes from a failure in rounds 1–5. Finalize may be deferred; that is the owner's choice. These rules still apply.

- **Commit only when `sh scripts/check-all.sh` exits 0.**
- **Assertions must be able to fail.** Each of these patterns appeared in round 5's `crates/simbiguity-physics/src/rigid_tests.rs`, and each is forbidden:
  - `|| true`
  - a relative tolerance of 1 or more (`< 10.0`)
  - a tolerance looser than this plan's figure for the same quantity
  - an `< N` bound where this plan gives a value with a tolerance
  - a comment like `// approx` excusing a loose check
- **Miss a number? Report it, don't move it.** Keep the plan's value and tolerance, then:
  - mark the test `#[ignore = "misses plan value: observed <x>"]`, or `test.skip("… observed <x>")`;
  - list it under NOT DELIVERED.

  Round 5's oscillator plan did exactly this for one row. That is the standard.
- **"Real WASM" means loading `site/pkg/*.wasm` and calling it.** No mocked engine. Tests that only check that a custom element registered don't count.
- **The ledger must agree with the review.**
  - Don't mark an item DELIVERED when the independent review says partly or missing.
  - Don't dispute the review without evidence: a test name that exists and passes, or a file and line.
  - Don't give "Superseded or dropped during workflow execution" as a reason unless you name what superseded it.
  - Round 5 claimed a test was "rewritten directly and passes" when it was unchanged. Don't do that.
- **If the review finds anything missing, keep working.** Fix it or ignore it honestly before completing. Don't complete with "0 delivered".
- **Don't loosen gates.** Coverage thresholds, size budgets and lint levels stay as they are, apart from changes this plan explicitly authorises. No empty or dummy commits.
- **Touch only what's listed.** No changes to `rust-toolchain.toml`, `.gitignore`, or unnamed crates and demos. No junk at the repo root.
- **No placeholders, fake output, or console-only pages.**
- **Capabilities.** New capabilities go in `capabilities.toml`, with `proves` entries naming real, passing tests.