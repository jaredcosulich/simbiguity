---
title: "Walkable worlds: triangle-mesh colliders and a first-person character controller"
mode: ui
createdAt: "2026-12-05T20:11:27Z"
dependsOn: ["shared-geometry-and-conventions-one-mesh-every-engine-and-the-renderer-accept"]
source: manual
---

## Summary

The House of Ambiguity is moving from fixed, framed views to free first-person movement: walk the halls, climb the stairs, lean over the banister. simbiguity's physics only knows a flat ground plane (`Ground` in `crates/simbiguity-physics/src/constraints.rs`). This plan adds static triangle-mesh colliders with a bounding volume hierarchy, and a kinematic character controller (a capsule that walks, slides along walls, steps up stairs, and stays on slopes) that any simbiguity game can use.

## Key Decisions

- **Mesh colliders use the shared geometry crate.** Build the static collider on `simbiguity-geometry`'s `TriMesh` and BVH instead of a physics-only mesh and BVH, so an outside program loads a room once and hands the same mesh to the renderer and to physics. The physics crate keeps only the collision response.
- **Static colliders are triangle meshes**, built once from level geometry (the same meshes the renderer draws, or simplified collision meshes from the glb importer), and indexed by an AABB tree for fast queries.
- **Kinematic, not dynamic, player.** The standard choice for first-person games: a capsule moved by sweep tests ("collide and slide") rather than forces, so walking feels precise and never jitters. It still pushes dynamic bodies it touches (via the rigid-body contacts plan) with a bounded force.
- **Real units, real gravity.** Eye height 1.6 m, capsule radius 0.3 m, walking 1.4 m/s (average human walking speed), step height 0.2 m (a typical stair riser), maximum walkable slope 45°. Each is a documented parameter with its source.
- **Deterministic.** Fixed timestep and no hidden state, so replays and saved games reproduce paths exactly.
- **Queries are general:** ray casts (for "what am I looking at"), sphere and capsule sweeps, overlap tests. Picking in the game uses the same ray cast.

## Implementation

### 1. Triangle mesh collider on the shared BVH

**New file**: `crates/simbiguity-physics/src/mesh_collider.rs`

A `MeshCollider` wraps `simbiguity_geometry::TriMesh` and `simbiguity_geometry::MeshBvh` (no BVH of its own: ray casts come from `MeshBvh::ray_cast`, broad-phase candidates from `MeshBvh::triangles_near`). Physics adds sphere sweep, capsule sweep and closest point on top. Degenerate triangles are rejected at build time with an error. (`bvh_matches_brute_force` is already pinned in `crates/simbiguity-geometry/src/bvh.rs`; this plan's row checks the collider's ray cast agrees with it.)

### 2. Character controller

**New file**: `crates/simbiguity-physics/src/character.rs`

`CharacterController { capsule, velocity, grounded }` with `step(input, colliders, dt)`: horizontal intent, gravity, collide-and-slide (up to 4 iterations), step-up, ground snapping, slope limit.

### 3. Bridge and demo

**Files**: `crates/simbiguity-physics-wasm/src/lib.rs` (mesh collider and controller exports)
**New file**: `site/demos/walk/index.html` (a small room with stairs and a ramp; WASD and mouse look)

### 4. Capabilities and model card

**File**: `crates/simbiguity-physics/capabilities.toml`

## Reused existing code

- `Vec3` and `Mat4` from `crates/simbiguity-math`
- `Aabb` and `Ray` from `crates/simbiguity-render/src/pick.rs` (move shared ray/AABB math into `simbiguity-math` so physics does not depend on render)
- Fixed-timestep stepping from `crates/simbiguity-core/src/clock.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ray_hits_nearest_triangle` | 2.0 m | ±1e-9 | required | ray from origin to a quad 2 m away, behind it another |
| `bvh_matches_brute_force` | 0 | — | required | mismatched hits over 10,000 seeded rays |
| `walks_up_a_staircase` | 2.0 m | ±0.01 | required | 10 risers of 0.2 m; final foot height |
| `cannot_climb_a_50_degree_slope` | ≤ 0.05 m | — | required | height gained after 3 s walking into it |
| `slides_along_a_wall_at_45_degrees` | 0.99 m/s | ±0.02 | required | 1.4 m/s × cos 45° along the wall |
| `falls_with_g` | 4.903 m | ±0.01 | required | drop over 1 s with g = 9.80665 |
| `controller_step_time_room_mesh` | ≤ 0.2 ms | — | advisory | 20,000-triangle room, WASM |

## Scenarios to Demonstrate

- Walk a room, climb stairs, walk up a ramp, fail to climb a steep slope
- Slide along a wall instead of sticking to it
- Walk off a ledge and fall
- Ray-cast highlight of whatever is under the crosshair