---
title: "Indirect light that updates live: irradiance probes, ambient occlusion and reflections"
mode: ui
createdAt: "2026-12-05T20:13:28Z"
source: manual
dependsOn: ["physically-based-materials-and-lights-in-real-units", "walkable-worlds-triangle-mesh-colliders-and-a-first-person-character-controller", "render-a-whole-house-first-person-camera-frustum-and-portal-culling-level-of-detail", "hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom"]
---

## Summary

Indoor realism is mostly indirect light: lamplight bouncing off a ceiling, warm wood colouring the walls, soft darkness in corners. Direct lighting alone (the PBR and shadow plans) looks like a stage set. This plan adds indirect lighting that updates when lights change, which matters because the House of Ambiguity's puzzles switch lights on and off: irradiance probes on a grid per room, refreshed progressively, plus ground-truth-checked ambient occlusion and screen-space reflections for polished wood and brass.

## Key Decisions

- **Irradiance probes, updated over a few frames** when a light changes (DDGI-style: probes trace rays against the scene, store irradiance and visibility in octahedral maps). No offline bake, so switching the chandelier relights the room by bounce within about half a second.
- **Ray tracing on the CPU in WASM** against the BVH from the walkable-worlds plan, a few hundred rays per probe per frame, budgeted. No WebGPU requirement.
- **GTAO (ground-truth ambient occlusion)** in screen space for contact shadows under furniture.
- **Screen-space reflections** with roughness-based blur and a probe fallback, for floors and brass.
- **A reference path tracer** (offline, in tests and an xtask) renders small scenes to check the probes converge to the right answer: the Cornell box is the test.

## Implementation

### 1. Reference path tracer

**New file**: `crates/simbiguity-render/src/pathtrace.rs` (tests and xtask only; not shipped to the browser)

### 2. Probes

**New file**: `crates/simbiguity-render/src/probes.rs` (placement per cell, ray budget, octahedral encoding, hysteresis)

### 3. Screen-space passes

**New files**: `site/js/shaders/gtao.frag`, `site/js/shaders/ssr.frag`
The new passes slot into the frame pipeline that the HDR plan creates.

### 4. Shading

The PBR fragment shader (created by the PBR plan) samples the probes for diffuse indirect light.

## Reused existing code

- The Rust BRDF and light units from the PBR plan
- BVH and ray queries from the walkable-worlds plan
- Room cells from the whole-house rendering plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cornell_box_probe_irradiance_matches_path_tracer` | 0 | ±10% | required | mean relative error over the walls |
| `white_furnace_probe_returns_one` | 1.0 | ±2% | required | closed white room, uniform emission |
| `probe_update_after_light_switch` | ≤ 0.5 s | — | target | to 90% of final irradiance |
| `gi_frame_cost` | ≤ 3 ms | — | advisory | probes + GTAO + SSR, reference machine, 1440p |

## Scenarios to Demonstrate

- The Foyer lit by the chandelier: red wallpaper tints the ceiling
- Chandelier switched off: the room falls to moonlight over half a second, no pop
- Polished floor reflecting the lit doorway