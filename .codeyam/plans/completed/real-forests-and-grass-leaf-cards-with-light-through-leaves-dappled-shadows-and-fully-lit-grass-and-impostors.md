---
title: "Real forests and grass: leaf cards with light through leaves, dappled shadows and fully lit grass and impostors"
mode: ui
createdAt: "2026-12-17T14:08:33Z"
source: manual
dependsOn: ["photographic-surfaces-scanned-cc0-materials-1024-procedural-bakes-detail-maps-and-no-visible-tiling"]
---

## Summary

Make forests and grass look like real vegetation. Today tree crowns are solid cone and ellipsoid hulls (`crates/simbiguity-plants-wasm/src/forest_meshes.rs`), so the forest reads as a diorama of lollipops, and grass and distant tree impostors are lit with a constant ambient and a Blinn-Phong hack (`site/js/shaders/grass.frag`, `site/js/shaders/impostor.frag`): no shadows, no sky light, no ambient occlusion. Foliage is the single biggest giveaway in outdoor scenes. This plan builds real foliage: leaf cards with scanned leaf textures, light through leaves, proper shadows, dense ground cover, and impostors lit by the same model as everything else.

## Key Decisions

- Grow tree geometry from the plants engine's branching structure and attach clustered leaf cards (alpha-tested, with scanned CC0 leaf and bark textures), instead of hull meshes.
- Foliage shading: two-sided leaves with thin-surface transmission (light through leaves), specular sheen, and per-instance hue/age variation driven by the seasons the plants engine already simulates.
- Shadow passes support alpha cutout so leaf shadows are dappled, not solid blobs.
- Grass and impostors go through the full lighting (sky irradiance, sun shadow lookup, GTAO, probes); impostors become octahedral impostors carrying normal and depth so they relight correctly.
- Density by distance: full geometry near, card clusters mid, impostors far, grass with distance-based thinning, all instanced.

## Implementation

### 1. Tree geometry from branch structure

**File**: `crates/simbiguity-plants-wasm/src/forest_meshes.rs`

Branch meshes plus leaf-card clusters per species, with LOD levels.

### 2. Foliage material and transmission

**File**: `site/js/shaders/pbr.frag`

Foliage mode: two-sided, alpha test, transmission, sheen.

### 3. Alpha-cutout shadows

**File**: `crates/simbiguity-render/src/shadow_pass.rs`

Cutout in depth passes for foliage.

### 4. Lit grass and impostors

**File**: `site/js/shaders/grass.frag`

Replace constant ambient with sky irradiance, shadow lookup and AO; same in `site/js/shaders/impostor.frag` with octahedral normal/depth atlases.

## Reused existing code

- `crates/simbiguity-plants` (branching, seasons), `crates/simbiguity-plants-wasm`
- `site/js/shaders/instanced_xform.vert` (instancing used by trees today)
- `crates/simbiguity-render/src/shadow_instances.rs`, `crates/simbiguity-render/src/shadow_pass.rs`
- `site/js/shaders/grass.vert` (wind sway)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `grass_receives_sun_shadow` | 1 | — | required | grass under a shadow caster is darker than in the open |
| `forest_flip_vs_reference` | ≤ 0.15 | — | target | realism board, once the reference draws foliage |
| `forest_frame_p99` | ≤ 16.7 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- Forest at midday with dappled leaf shadows on the ground
- Backlit leaves glowing at sunset
- Meadow with dense grass lit and shadowed like the trees
- Autumn colour variation across a hillside