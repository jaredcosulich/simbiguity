---
title: "Soft shadows for sun, spot and point lights"
mode: ui
createdAt: "2026-12-05T18:37:23Z"
source: manual
dependsOn: ["physically-based-materials-and-lights-in-real-units", "hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom"]
---

## Summary

An old house is made of shadows. This plan adds shadow mapping for the sun, spot lights and point lights, with soft filtered edges. A chandelier's light through banisters, a candle's flicker on a wall, the sigil hidden in a shadow: puzzles in the House of Ambiguity depend on shadows being right.

## Key Decisions

- **One shadow map per shadow-casting light, up to 4 casters per frame.** Sun: orthographic fit to the view's bounds. Spot: perspective from the cone. Point: cube map rendered in 6 passes.
- **PCF with a Poisson disk** for soft edges, with penumbra width scaled by light size (a large bulb casts softer shadows than a small one, as in reality).
- **Slope-scaled depth bias** computed in Rust and tested, so acne and peter-panning are fixed by numbers, not by eye.
- **Shadow matrices in Rust.** Light view/projection math lives in `shadow.rs` and is unit-tested; the GPU only samples.

## Implementation

### 1. Shadow math

**New file**: `crates/simbiguity-render/src/shadow.rs`

Light view-projection for each light kind, cube-face matrices, bias, and a CPU reference `in_shadow(point, occluders, light)` used by tests.

### 2. Depth passes as commands

**Files**: `crates/simbiguity-render/src/commands.rs`, and the frame pipeline (`pipeline.rs`) added by the HDR plan

Add a new depth-only program, depth-only targets (2D and cube), and pipeline steps that render casters before the main pass.

### 3. Sampling in the PBR shader

**Files**: `site/js/shaders/pbr.frag`, `site/js/webgl2-executor.js`
**New file**: `site/js/shaders/depth.frag`

## Reused existing code

- `Mat4` and projection helpers from `crates/simbiguity-math`
- `OrbitCamera` from `crates/simbiguity-render/src/camera.rs`
- `Aabb` from `crates/simbiguity-render/src/pick.rs` for fitting the sun's frustum

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `point_under_box_is_shadowed` | 1 | — | required | 1 = shadowed, sun straight overhead |
| `point_beside_box_is_lit` | 0 | — | required | |
| `cube_faces_cover_the_sphere` | 1 | — | required | 1 = every sampled direction hits exactly one face |
| `shadow_pass_cost_four_lights` | ≤ 3 ms | — | advisory | reference machine, 1440p |

## Scenarios to Demonstrate

- A chair under a hanging bulb: a soft shadow that sharpens as the bulb shrinks
- Sunlight through a window frame casting a grid on the floor
- A point light inside a lattice casting patterns in every direction