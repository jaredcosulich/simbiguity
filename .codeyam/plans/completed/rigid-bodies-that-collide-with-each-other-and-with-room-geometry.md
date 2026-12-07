---
title: "Rigid bodies that collide with each other and with room geometry"
mode: ui
createdAt: "2026-12-05T20:11:27Z"
source: manual
dependsOn: ["walkable-worlds-triangle-mesh-colliders-and-a-first-person-character-controller", "shared-material-catalog-one-cited-source-for-how-every-material-looks-moves-heats-and-sounds"]
---

## Summary

Rigid bodies in simbiguity collide only with a flat ground (`resolve_rigid_ground_collision` in `crates/simbiguity-physics/src/collide.rs`). In a walkable house, objects must rest on tables, slide on shelves, bump into each other and be pushed by the player. This plan adds rigid-body contacts with each other and with static triangle meshes, using a sequential-impulse solver with friction and restitution, and keeps the accuracy bar the rigid-body tests already set.

## Key Decisions

- **Friction, bounciness and density come from the shared catalog.** Contact friction uses `simbiguity-materials`' measured pairs, its combining rule and its finish and wetness modifiers; masses use catalog density. Bodies still accept raw numbers for tests and textbook examples.
- **Shapes: sphere, box, capsule, convex hull** (convex hulls for imported props). Narrow phase via GJK + EPA for convex pairs, with fast paths for sphere and box pairs.
- **Body vs static mesh** uses the BVH from the walkable-worlds plan.
- **Sequential impulses with warm starting**, Coulomb friction (pyramid or cone), restitution, and a sleeping threshold so a room full of still objects costs nothing.
- **Deterministic ordering** of contacts and solver iterations, so replays are exact.
- **Accuracy tests are textbook setups** (inclines, stacks, Newton's cradle with boxes), not "looks right".

## Implementation

### 1. Shapes and narrow phase

**Files**: `crates/simbiguity-physics/src/rigid.rs` (new `Shape` variants)
**New files**: `crates/simbiguity-physics/src/gjk.rs`, `crates/simbiguity-physics/src/contacts.rs`

### 2. Broad phase

Dynamic AABB tree over bodies; reuse the BVH from the walkable-worlds plan for static meshes.

### 3. Solver

**Files**: `crates/simbiguity-physics/src/integrate.rs`, `crates/simbiguity-physics/src/collide.rs`

### 4. Capabilities and model card

**File**: `crates/simbiguity-physics/capabilities.toml`

## Reused existing code

- `RigidBody`, `Shape` and inertia helpers in `crates/simbiguity-physics/src/rigid.rs`
- Ground friction and restitution impulses in `crates/simbiguity-physics/src/collide.rs`
- Existing rigid-body accuracy tests in `crates/simbiguity-physics/src/rigid_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `box_slides_down_incline_mu_0_2` | 3.205 m/s² | ±1% | required | 30°: g(sin θ − μ cos θ), g = 9.80665 |
| `box_rests_on_incline_mu_0_7` | 0 | ±1e-4 | required | speed after 5 s (tan 30° = 0.577 < 0.7) |
| `stack_of_ten_boxes_is_stable` | ≤ 1e-3 m | — | required | top box drift over 10 s |
| `elastic_sphere_pair_swaps_velocity` | 1.0 m/s | ±1e-6 | required | equal masses, e = 1 |
| `box_on_static_mesh_table_rests` | ≤ 1e-4 m/s | — | required | |
| `existing_rigid_tests_still_pass` | 1 | — | required | |
| `hundred_sleeping_bodies_step_time` | ≤ 0.05 ms | — | advisory | |

## Scenarios to Demonstrate

- Books knocked off a shelf land and settle on the floor
- A stack of crates the player can topple
- A box resting on a slope that starts sliding when friction is lowered