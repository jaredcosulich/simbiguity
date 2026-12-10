---
title: "Everything made of something: catalog materials with textures on every object, triplanar mapping and bevelled edges"
mode: ui
createdAt: "2026-12-08T17:42:52Z"
source: manual
dependsOn: ["realistic-by-default-one-look-every-3d-demo-uses-with-shadows-bounce-light-auto-exposure-and-dynamic-resolution"]
---

## Summary

The second reason the demos look fake is that almost nothing in them is *made* of anything. The cited material catalog (`simbiguity-materials`) knows oak, pine, brass, plaster, linen and twenty more, and `simbiguity-texture` can generate grain, plaster and tarnish — yet the walk demo's pine crates are plain tan boxes, and the house's tables and walls are single RGB values. Real objects also never have razor-sharp edges: a slightly rounded edge catches a line of highlight, and that is much of what makes a box read as a crate rather than a polygon. This plan makes **"made of a catalog material" the only way to colour a 3D object**. A one-call conversion turns a catalog id (with finish and wetness) into a full PBR material *with* its procedural textures. **Triplanar mapping** lets boxes and imported meshes without UVs still show grain running the right way. **Bevelled primitives** become the default shapes. Flat-colour PBR literals are limited to emissive and debug geometry.

## Key Decisions

- **`render_material(id, finish, wetness, seed)` lives in the render crate** (presentation may use the foundation `simbiguity-materials` and the presentation `simbiguity-texture`). It reads `Look` (albedo, roughness, IOR, texture key), runs `apply_finish` / `apply_wetness`, and attaches the texture preset's maps. Textures are cached per (preset, seed, size), so a room full of pine crates generates pine once.
- **Per-object variation by seed**: each instance gets a different seed and UV offset, so twenty crates are not twenty identical copies — one of the most visible tells in fake scenes.
- **Triplanar projection** in `pbr.frag` (blend three planar projections by the normal) whenever a mesh has no UVs, scaled in world units so grain is the right size.
- **Bevels by default**: `TriMesh::rounded_cuboid(size, radius, segments)` and bevelled cylinders, with radius defaulting to about 3 mm (material-dependent). The walk, house and physics scenes use them. Collision shapes stay as the exact boxes.
- **Enforced**: the realism-floor check from the realistic-look plan is extended so 3D bridges may not call `Material::pbr` with literal colours except for emissive or debug-tagged nodes.

## Implementation

### 1. Catalog to render material

**New file**: `crates/simbiguity-render/src/catalog_material.rs`

`render_material`, a texture cache keyed by preset and seed, and per-instance variation. Uses `find` from `crates/simbiguity-materials/src/catalog.rs` and `Preset` from `crates/simbiguity-texture/src/library.rs`.

### 2. Triplanar mapping

**File**: `site/js/shaders/pbr.frag`

A triplanar path chosen by a material flag; `Maps` in `crates/simbiguity-render/src/scene.rs` gains `triplanar: bool` and a world-space scale.

### 3. Bevelled primitives

**File**: `crates/simbiguity-geometry/src/shapes.rs`

`rounded_cuboid` and `bevelled_cylinder`, with smooth normals on the rounds.

### 4. Migrate the scenes

**Files**: `crates/simbiguity-walk-wasm/src/props.rs`, `crates/simbiguity-walk-wasm/src/view.rs`, `crates/simbiguity-house-wasm/src/house_scene.rs`, `crates/simbiguity-physics-view/src/lib.rs`

Every prop gets a catalog id (crates → pine, books → linen/leather, tables → oak, walls → lime-plaster, floor → floorboards), with bevels and a per-object seed.

## Reused existing code

- `find`, `Look` from `crates/simbiguity-materials/src/catalog.rs` and `crates/simbiguity-materials/src/lib.rs`
- `apply_finish`, `apply_wetness`, `Finish` from `crates/simbiguity-materials/src/modifiers.rs`
- `Preset` and the generators in `crates/simbiguity-texture/src/library.rs`
- `piece_material` and `surface_of` already used in `crates/simbiguity-walk-wasm/src/view.rs`
- `TriMesh::cuboid` from `crates/simbiguity-geometry/src/shapes.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `render_material_matches_catalog_albedo` | 0 | 1e-6 | required | flat (untextured) path, oak |
| `texture_cache_generates_each_preset_once` | 1 | 0 | required | generations for 20 pine crates |
| `rounded_cuboid_volume` | 0.99998 | ±1e-4 | required | 1 m cube, r = 3 mm: (a−2r)³ + 6(a−2r)²r + 3π(a−2r)r² + (4/3)πr³, 16 segments per round |
| `triplanar_weights_sum_to_one` | 1.0 | 1e-9 | required | any normal |
| `no_literal_colours_in_3d_bridges` | 0 | 0 | required | violations |

## Scenarios to Demonstrate

- Walk demo: pine crates with grain and rounded edges catching the light; every crate subtly different
- House tables in oak, plaster walls, floorboards
- An imported model without UVs, textured by triplanar mapping
- Wet ramp in the walk demo darkening and turning glossy