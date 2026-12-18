---
title: "Terrain that looks like real ground: layered scanned materials chosen by slope, moisture and snow from the simulations"
mode: ui
createdAt: "2026-12-17T14:08:33Z"
source: manual
dependsOn: ["photographic-surfaces-scanned-cc0-materials-1024-procedural-bakes-detail-maps-and-no-visible-tiling"]
---

## Summary

Make terrain look like real ground from a plane window and from a footpath. Today the landscape is coloured per vertex from slope and elevation (`site/js/shaders/terrain.vert`) with no textures or detail normals (`crates/simbiguity-render-wasm/src/landscape_scene.rs`), so it reads as washed-out and smooth. Flight Simulator's ground is layered scanned materials (grass, soil, rock, scree, sand, snow) blended by height and slope, with macro variation and detail at every distance. This plan adds that layered terrain material, driven by our own simulations (erosion, moisture, snow) instead of painted masks.

## Key Decisions

- Splat 6–8 material layers (scanned sets from the scanned-materials plan) chosen per texel from simulation fields: slope, height, flow accumulation and sediment from `simbiguity-terrain`, soil moisture from `simbiguity-moisture`, snow cover from `simbiguity-snow`.
- Height-based blending between layers (stones poke through grass) instead of linear fades, plus triplanar sampling on steep faces (cliffs today stretch).
- Distance handling: detail normals near, macro colour variation mid, a low-resolution colour/roughness map far, so the ground has texture from 1 m to 20 km without tiling.
- Parallax occlusion on near terrain for real-looking gravel and roots; reuse the POM already in `pbr.frag`.
- Terrain shades through the same lighting as everything else (shadows, sky light, GTAO, probes), not a special path.

## Implementation

### 1. Layer weights from simulations

**File**: `crates/simbiguity-render-wasm/src/landscape_scene.rs`

Build a splat weight texture per clipmap level from the terrain, moisture and snow fields.

### 2. Terrain material shader

**File**: `site/js/shaders/terrain.vert`

Pass world position and normal; move colour selection to a fragment path through `pbr.frag` with a terrain material mode (height blend, triplanar, detail, macro, far map).

### 3. Clipmap texture streaming

**File**: `crates/simbiguity-render/src/clipmap.rs`

Per-level splat and far-colour maps updated as the camera moves.

## Reused existing code

- `crates/simbiguity-render/src/clipmap.rs` (7-level clipmap)
- `site/js/shaders/pbr.frag` (triplanar mapping, parallax occlusion)
- `crates/simbiguity-terrain`, `crates/simbiguity-moisture`, `crates/simbiguity-snow` (fields driving the layers)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `terrain_layers_follow_slope_and_moisture` | 0 | — | required | layer chosen against a hand-built slope/moisture fixture |
| `landscape_detail_energy_vs_reference` | ≤ 0.5 | — | target | realism board |
| `landscape_frame_p99` | ≤ 16.7 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- Fly-over at 2 km: varied fields, scree, river banks, snow line
- Standing on a path: gravel, grass and soil with real detail
- Cliff face without texture stretching
- Wet valley floor after rain vs dry ridge