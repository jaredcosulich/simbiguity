---
title: "Reflections of the real world: a high-resolution prefiltered sky and live reflection probes"
mode: ui
createdAt: "2026-12-17T14:08:25Z"
source: manual
dependsOn: ["realism-you-can-see-score-every-flagship-demo-at-full-resolution-against-a-high-sample-reference-including-detail-and"]
---

## Summary

Make shiny things reflect the world properly. Outside the screen-space reflection pass, `pbr.frag` uses the diffuse sky irradiance divided by pi as its specular environment, and the prefiltered sky map is only 32×32 at the top mip (`crates/simbiguity-render/src/ibl.rs`). Metal, glass, wet roads and water therefore look dull, and anything SSR cannot see (off-screen, behind the camera) falls back to almost nothing. This plan gives every scene a proper specular environment: a high-resolution prefiltered sky, and live reflection probes captured from the scene in demos that are not baked.

## Key Decisions

- Prefilter the sky (including clouds and sun) into a 256×256 octahedral map with GGX-importance-sampled mips, updated when the sun or weather changes, and sample it in `pbr.frag` for specular instead of irradiance/π.
- Live local reflection probes: a small set of cube captures placed per room or area, updated a face per frame, with box-parallax correction. The baked scenes already have parallax-corrected probes; reuse that maths.
- SSR blends into probes and then sky with roughness-aware fades, removing the hard fallback.
- Horizon occlusion and specular occlusion from GTAO so reflections don't leak in crevices.

## Implementation

### 1. Higher-resolution prefiltered sky

**File**: `crates/simbiguity-render/src/ibl.rs`

256² top mip, GGX prefilter per mip, refresh on sky change.

### 2. Specular environment in the main shader

**File**: `site/js/shaders/pbr.frag`

Sample prefiltered sky and the nearest probes for specular; specular occlusion.

### 3. Live reflection probes

**New file**: `crates/simbiguity-render/src/reflection_probes.rs`

Placement, time-sliced capture, parallax correction (shared with `crates/simbiguity-render/src/bake`).

### 4. SSR blending

**File**: `site/js/shaders/ssr.frag`

Roughness-aware fade into probe and sky results.

## Reused existing code

- `crates/simbiguity-render/src/ibl.rs` (`SkyIbl` mip strip)
- `crates/simbiguity-render/src/bake` (box-parallax reflection probes)
- `site/js/shaders/ssr.frag`, `site/js/shaders/gtao.frag`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `prefiltered_sky_top_mip_size` | >= 256 | — | target | pixels |
| `mirror_sphere_matches_reference_env` | ≤ 0.05 | — | target | FLIP of a mirror sphere against the path tracer |
| `rough_metal_specular_energy` | 1.0 | ±3% | required | white-furnace style energy check against the reference |

## Scenarios to Demonstrate

- Brass and chrome objects in the flagship room reflecting the room
- Wet street or puddle reflecting the sky and buildings
- Camera turned so SSR has nothing on screen: reflections still correct