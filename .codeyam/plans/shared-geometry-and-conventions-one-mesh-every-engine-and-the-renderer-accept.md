---
title: "Shared geometry and conventions: one mesh every engine and the renderer accept"
mode: backend
createdAt: "2026-12-06T15:11:00Z"
source: manual
---

## Summary

A program that builds a world from simbiguity's engines needs to hand the same room to several of them: the renderer draws it, physics collides with it, acoustics and heat need its surface areas and volume. Today the only triangle mesh and bounding box live in the renderer (`crates/simbiguity-render/src/mesh.rs`, `crates/simbiguity-render/src/pick.rs`), which engines may not depend on. So the queued walkable-worlds plan would add its own mesh and BVH inside physics, and a world would be loaded and converted twice. Nothing writes down units or axes either, so each engine could pick its own. This plan adds `simbiguity-geometry`, a foundation crate of shared geometry types, plus one page of conventions. Every engine and the renderer can then accept the same mesh, and an outside program loads a room once and passes it everywhere.

## Key Decisions

- **Foundation layer, beside `simbiguity-math`.** Plain geometry with no simulation or rendering logic, so every engine and the renderer may depend on it without breaking the layering rules.
- **What it holds:**
  - `TriMesh`: positions, normals, UVs, indices, and a material id per triangle (matching `simbiguity-materials` ids)
  - `Aabb`, `Transform` (position, rotation, scale), `Ray`, and ray–triangle and ray–box tests
  - a BVH for fast ray and overlap queries, shared by renderer picking, physics colliders and sound occlusion
  - measurements: surface area, enclosed volume, centroid, and area per material
  - the `.sbmesh` decoder from the Blender import plan, so physics and acoustics can read the same file the renderer draws
- **The renderer keeps its GPU-side mesh.** `simbiguity-render` builds its draw meshes from a `TriMesh`, and its picking moves onto the shared `Aabb` and BVH. Render-specific packing stays in the renderer.
- **One conventions page, enforced where it can be.** SI units throughout (metres, kilograms, seconds, kelvin internally, radians), a right-handed Y-up frame with −Z forward, and counter-clockwise front faces. Put it in the crate docs and a short `CONVENTIONS.md`, and test it where possible (for example, that every mesh builder produces outward-facing normals).

## Investigation

- `crates/simbiguity-render/src/mesh.rs` defines `Mesh`; `crates/simbiguity-render/src/pick.rs` defines `Aabb`. Both are render-only today.
- The walkable-worlds plan would create its own mesh collider and BVH inside the physics crate, with colliders "built once from level geometry (the same meshes the renderer draws)". Physics can't depend on the renderer, so that plan needs this shared type.
- The Blender import plan writes `.sbmesh` and decodes it at runtime for the renderer only.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-geometry/src/lib.rs`

`#![no_std]` + `alloc`, depending only on `simbiguity-math`, with a `GeometryError` enum and module docs that teach the conventions.

### 2. Types and queries

**New file**: `crates/simbiguity-geometry/src/trimesh.rs`

`TriMesh` with builders (box, plane, cylinder, sphere, room shell with openings) and measurements (area, volume, centroid, area per material).

**New file**: `crates/simbiguity-geometry/src/bvh.rs`

The BVH, plus `Aabb`, `Ray` and intersection tests.

### 3. Move the renderer onto it

**File**: `crates/simbiguity-render/src/pick.rs`

Use the shared `Aabb` and BVH. Make `crates/simbiguity-render/src/mesh.rs` build its `Mesh` from a `TriMesh`, keeping the existing builders' output byte-identical (golden hashes unchanged).

### 4. Point the queued plans at it

Update the walkable-worlds plan to build its mesh collider on `TriMesh` and the shared BVH (no BVH of its own), and the Blender import plan to decode `.sbmesh` into a `TriMesh` here. Both now depend on this plan.

### 5. Conventions page and registration

**New file**: `CONVENTIONS.md`

Units, axes, winding, angle units, time steps and seeding, with a pointer to the tests that check them. Add a `geometry` umbrella feature and a `capabilities.toml`, and register the crate as foundation in the architecture plan's layer table (or let that plan register it if it hasn't landed).

## Reused existing code

- `Vec3`, `Quat` and `Mat4` from `crates/simbiguity-math/src/vec.rs`, `crates/simbiguity-math/src/quat.rs` and `crates/simbiguity-math/src/mat.rs`
- `Mesh` builders in `crates/simbiguity-render/src/mesh.rs` and `Aabb` in `crates/simbiguity-render/src/pick.rs`, which move onto the shared types

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `unit_cube_has_area_six` | 6 m² | ±1e-12 | required | |
| `unit_cube_encloses_one_cubic_metre` | 1 m³ | ±1e-12 | required | signed volume by the divergence theorem |
| `ray_hits_unit_cube_four_and_a_half_metres_away` | 4.5 m | ±1e-12 | required | ray from (0, 0, 5) along −Z, cube centred at the origin |
| `room_shell_area_per_material` | 85 m² | ±1e-9 | required | 5 × 4 × 2.5 m room: 2(20 + 12.5 + 10) |
| `bvh_matches_brute_force` | 0 mismatches | exact | required | 10 000 seeded rays |
| `render_meshes_unchanged_by_the_move` | 0 differing bytes | exact | required | golden hashes |

## Tests

- `every_builder_faces_outward`: each mesh builder's normals point away from its centroid, as the conventions require.

## Scenarios to Demonstrate

- One room mesh, loaded once, drawn by the renderer and used as a physics collider
- The conventions page, with a diagram of the axes