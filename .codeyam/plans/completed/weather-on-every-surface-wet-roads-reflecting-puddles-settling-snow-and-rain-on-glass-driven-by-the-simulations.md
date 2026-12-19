---
title: "Weather on every surface: wet roads, reflecting puddles, settling snow and rain on glass, driven by the simulations"
mode: ui
createdAt: "2026-12-17T14:08:33Z"
source: manual
dependsOn: ["photographic-surfaces-scanned-cc0-materials-1024-procedural-bakes-detail-maps-and-no-visible-tiling", "reflections-of-the-real-world-a-high-resolution-prefiltered-sky-and-live-reflection-probes"]
---

## Summary

Weather that shows on every surface. Much of GTA VI's realism comes from surfaces that respond to the world: roads darkened and glossy after rain, puddles that reflect, streaks on windows, dust in corners, snow settling on ledges and branches. We already simulate rain, soil moisture, snow and moisture soaking into materials, but the 3D views barely show it. This plan connects those simulations to a surface-weather layer every material can carry.

## Key Decisions

- One material layer, applied by `pbr.frag` to any catalog material: wetness (darker albedo, lower roughness, porosity-dependent), standing water in height-map hollows (mirror-smooth, with rain ripple normals), snow cover on up-facing surfaces, dust and grime by exposure and ambient occlusion.
- Driven by simulation state, not hand-painted: rain rate and time since rain from `simbiguity-weather`, porosity and soak from `simbiguity-moisture`, accumulation from `simbiguity-snow`.
- Puddles use the new reflection environment (sky and probes), so the plan follows the reflections plan.
- Rain on glass (drops and streaks) for windows and the camera lens.

## Implementation

### 1. Surface weather layer

**File**: `site/js/shaders/pbr.frag`

Wetness, puddles, snow, dust as a layer over the base material.

### 2. Weather inputs

**New file**: `crates/simbiguity-render/src/surface_weather.rs`

Per-scene and per-material weather state from the weather, moisture and snow engines.

### 3. Rain on glass

**File**: `site/js/shaders/transmission.frag`

Droplets and streaks on transparent surfaces.

## Reused existing code

- `crates/simbiguity-render/src/rain.rs` (rain rendering)
- `crates/simbiguity-weather`, `crates/simbiguity-moisture`, `crates/simbiguity-snow`
- `crates/simbiguity-render/src/brdf_layers.rs` (layered BRDF)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `wet_surface_darkens_by_porosity` | 0 | — | required | ordering check: porous surfaces darken more than sealed ones |
| `puddle_mirror_vs_reference` | ≤ 0.08 | — | target | FLIP against the path tracer |
| `snow_settles_on_up_facing_only` | 0 | — | required | snow on surfaces facing away from the sky |

## Scenarios to Demonstrate

- Street before, during and an hour after rain
- Puddle reflecting a lit window at night
- First snow settling on a roof and branches but not walls
- Rain streaking down a window with the room behind it