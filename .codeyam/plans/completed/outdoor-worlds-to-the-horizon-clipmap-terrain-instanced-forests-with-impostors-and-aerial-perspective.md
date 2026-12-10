---
title: "Outdoor worlds to the horizon: clipmap terrain, instanced forests with impostors, and aerial perspective"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
---

## Summary

Every natural scene in this round — a hillside, a forest, a field of grass, a flock over the sea — is far bigger than a room, and the renderer is built for rooms. It draws whole meshes per node with a simple `LodLevel` swap (`crates/simbiguity-render/src/scene.rs`), and its only instancing (`Instances`, `DrawInstanced` in `crates/simbiguity-render/src/commands.rs`) gives each copy just a position offset, so a thousand trees cannot each lean, turn and scale. Distant hills also look as crisp as near ones, because the sky's atmosphere (`simbiguity-sky`) colours the sky but not the air between you and the land. This plan builds the shared **outdoor rendering foundation**: heightfield terrain drawn with **geometry clipmaps** (detail rings centred on the camera), **instancing with full per-instance transforms** plus LOD and **billboard impostors** for distant copies, and **aerial perspective** — distant objects fade toward the sky colour by Rayleigh and aerosol extinction, the reason far mountains look blue.

## Key Decisions

- **Geometry clipmaps** (Losasso & Hoppe 2004; GPU variant Asirvatham & Hoppe 2005): nested square rings of a fixed vertex grid, each twice as coarse, fetching heights from a texture. Cost stays constant as the world grows, there are no cracks between rings (blended transition regions), and the heightfield itself comes from any source (the terrain engine, an imported DEM, or a test pattern).
- **Per-instance transform as 4 × `f32` rows** (translation, rotation quaternion, uniform scale, tint) in a new `DrawInstancedTransforms` command; the existing offset-only path stays for current scenes, so nothing re-renders differently.
- **Impostors** rendered in Rust-encoded passes into an octahedral atlas (the probe code already has octahedral mapping in `crates/simbiguity-render/src/probes/octahedral.rs`), chosen by projected size like `LodLevel`.
- **Aerial perspective from the existing sky model**: transmittance `T = exp(−(τ_R + τ_A)·d / H)` per channel using `rayleigh_depth` and `aerosol_depth`, in-scatter toward the sun colour from `sunlight`. Computed in a froxel volume like the existing participating-media pass (`crates/simbiguity-render/src/media.rs`), so fog, dust and aerial perspective compose.
- **Floating origin**: the camera-relative rendering origin moves with the walker so 10 km worlds keep `f32` precision in the shader.

## Implementation

### 1. Clipmap terrain

**New file**: `crates/simbiguity-render/src/clipmap.rs`

Ring meshes, per-frame ring offsets and height-texture updates (toroidal), normals from heights. A `Terrain` node kind on `Scene`. Shader: `site/js/shaders/terrain.vert` (new) reusing `site/js/shaders/pbr.frag` with a slope/height material blend.

### 2. Transform instancing and impostors

**File**: `crates/simbiguity-render/src/scene.rs`

`InstanceSet { mesh, material, transforms, lods, impostor }`; encoding in `crates/simbiguity-render/src/commands.rs` and `crates/simbiguity-render/src/decode.rs`; frustum culling per instance using `crates/simbiguity-render/src/cull.rs`. New `site/js/shaders/instanced_xform.vert` (new).

### 3. Aerial perspective

**File**: `crates/simbiguity-render/src/media.rs`

An `Atmosphere` medium fed by turbidity and sun direction, combined into the existing froxel pass (`site/js/shaders/air.frag`).

### 4. Demo

**New file**: `site/demos/landscape/index.html`

A 4 km procedural test heightfield with 10 000 instanced rocks, walkable with the first-person controller, time-of-day slider.

## Reused existing code

- `LodLevel`, `Instances` from `crates/simbiguity-render/src/scene.rs`
- frustum tests in `crates/simbiguity-render/src/cull.rs`
- octahedral mapping in `crates/simbiguity-render/src/probes/octahedral.rs`
- `rayleigh_depth`, `aerosol_depth`, `sunlight` from `crates/simbiguity-sky/src/atmosphere.rs`
- `Medium` and the froxel pass from `crates/simbiguity-render/src/media.rs`
- the first-person character controller (`crates/simbiguity-physics/src/character.rs`) for walking

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `clipmap_rings_have_no_cracks` | 0 | 1e-6 | required | max height gap at ring borders, any camera offset |
| `clipmap_vertex_count_independent_of_world_size` | 0 | 0 | required | 1 km vs 100 km world |
| `aerial_transmittance_10km_clear_air` | 0.874 | ±0.01 | target | green channel, β_R = 13.5e-6 /m, Rayleigh only, sea level, horizontal path |
| `instance_transform_roundtrip` | 0 | 1e-6 | required | encode → decode |
| `ten_thousand_instances_encode_cost` | ≤ 2 ms | — | advisory | culling + encoding, native release |

## Scenarios to Demonstrate

- Standing on a hill at noon: near rocks crisp, far ridges blue-grey
- Sunset: distant hills turn warm then fade
- Flying high: clipmap rings visible in a debug view, no cracks
- Empty world (flat heightfield, no instances)