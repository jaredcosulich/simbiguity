---
title: "Things that squash and bend: soft bodies with neo-Hookean XPBD and plastic deformation"
mode: ui
createdAt: "2026-12-08T00:11:29Z"
source: manual
---

## Summary

Every solid in simbiguity is either perfectly rigid (`simbiguity-physics` rigid bodies) or a thin sheet or line (cloth and rope via XPBD, `crates/simbiguity-physics/src/xpbd.rs`). Real objects squash and bend: a rubber ball flattens as it bounces, a cushion dents under a hand, a bread loaf springs back, a copper wire or a spoon bends and *stays* bent, a tin can crumples. This plan adds **volumetric deformable bodies**: tetrahedral meshes solved with XPBD using the stable **neo-Hookean** constraints of Macklin & Müller 2021, driven by each material's cited Young's modulus and Poisson's ratio, plus **plasticity** (a von Mises yield strength; strain past it becomes permanent by updating the rest shape) so metals bend and stay bent. Soft bodies collide with rigid bodies and the room through the existing contact machinery and render through the physics-view crate like cloth does.

## Key Decisions

- **XPBD, not explicit FEM**: it reuses the cloth solver's stability at large stiffness and fixed small substeps, stays deterministic, and its compliance `α = 1/(E·V)` maps directly to the catalog's Young's modulus — so the numbers mean what they say. Constraint ordering is fixed and graph-coloured, matching the SIMD plan's batches.
- **Stable neo-Hookean** (Macklin & Müller 2021: separate deviatoric and hydrostatic constraints) handles near-incompressible rubber (ν → 0.5) without locking or inversion blow-ups; the Lamé parameters come from `E` and `ν`.
- **Plasticity by rest-shape update** (Müller & Gross 2004; O'Brien et al. 2002): when the deviatoric strain exceeds `σ_y / E`, the excess flows into a plastic strain stored per tet, capped by a maximum. Yield strength is a new cited catalog value (copper, brass, steel, aluminium, lead; none for rubber).
- **Meshing**: a deterministic tetrahedraliser for primitives (box, sphere, cylinder, rod) and a voxel-based one for imported closed meshes; skinning a render mesh to the tets (barycentric embedding) keeps visual detail independent of simulation resolution.
- **Validated by beam theory**: cantilever deflection and uniaxial stretch are the worked-example tests.

## Implementation

### 1. Tet meshes

**New file**: `crates/simbiguity-geometry/src/tetmesh.rs`

`TetMesh` (vertices, tets, rest volumes), tetrahedralisers for primitives and voxelised closed `TriMesh`, barycentric embedding of a surface mesh. Exported from `crates/simbiguity-geometry/src/lib.rs`.

### 2. Soft-body solver

**New file**: `crates/simbiguity-physics/src/softbody.rs`

`SoftBody::new(tet_mesh, material)`, neo-Hookean deviatoric + hydrostatic XPBD constraints, plastic strain update, contacts against rigid bodies and `MeshCollider` (reusing the cloth collider path in `crates/simbiguity-physics/src/cloth_collider.rs`), stepping inside `World` in `crates/simbiguity-physics/src/world.rs`.

### 3. Yield data

**File**: `crates/simbiguity-materials/src/lib.rs`

`yield_strength: Option<Cited<f64>>` on `Elastic`; values in `crates/simbiguity-materials/src/catalog.rs`. (Shared with the fracture plan's `Strength` block if that lands first — whichever plan is second reuses the block.)

### 4. View and demo

**File**: `crates/simbiguity-physics-view/src/lib.rs`

A soft-body view producing deformed render meshes (like `crates/simbiguity-physics-view/src/cloth.rs`). Demo: rubber ball bounce, a cushion pressed by a hand (the hands engine), a copper wire bent by a lever and released.

## Reused existing code

- XPBD projection and compliance from `crates/simbiguity-physics/src/xpbd.rs`
- `Collider` from `crates/simbiguity-physics/src/cloth_collider.rs`, `MeshCollider` from `crates/simbiguity-physics/src/mesh_collider.rs`
- `Elastic` (`youngs_modulus`, `poisson_ratio`) from `crates/simbiguity-materials/src/lib.rs`
- the cloth view in `crates/simbiguity-physics-view/src/cloth.rs`
- `TriMesh`, `Bvh` from `simbiguity-geometry`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cantilever_tip_deflection` | 3.2 mm | ±5% | required | L = 0.2 m, 10 mm square, E = 1 MPa, F = 1 mN: FL³/(3EI) |
| `uniaxial_stretch_recovers_youngs_modulus` | 1.0 | ±3% | required | measured E / input E |
| `rubber_volume_preserved_when_squashed` | 0 | ≤ 1% | required | ν = 0.49, 20 % compression |
| `copper_permanent_strain_after_yield` | 5.98e-4 | ±5% | required | loaded to 2σ_y/E, σ_y = 70 MPa, E = 117 GPa |
| `below_yield_returns_to_rest` | 0 | ≤ 1e-6 | required | max vertex drift after unloading |
| `softbody_deterministic` | 0 | 0 | required | state hash, native vs WASM |
| `rubber_ball_1000_tets_frame_cost` | ≤ 4 ms | — | advisory | one 60 Hz frame, native release |

## Scenarios to Demonstrate

- Rubber ball bouncing, visibly squashing on contact
- A cushion dented by the hand and slowly recovering
- Copper wire bent past yield, released, stays bent; steel rod springs back
- Soft body resting on a rigid shelf next to a rigid box