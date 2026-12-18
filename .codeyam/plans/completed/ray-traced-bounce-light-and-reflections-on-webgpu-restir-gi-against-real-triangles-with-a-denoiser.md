---
title: "Ray-traced bounce light and reflections on WebGPU: ReSTIR GI against real triangles with a denoiser"
mode: ui
createdAt: "2026-12-17T14:08:25Z"
source: manual
dependsOn: ["a-webgpu-renderer-for-the-live-3d-view-at-parity-with-webgl2-which-stays-as-the-fallback", "realism-you-can-see-score-every-flagship-demo-at-full-resolution-against-a-high-sample-reference-including-detail-and"]
---

## Summary

Ray-traced bounce light and reflections in the live view, on the WebGPU renderer. Live indirect light today comes from irradiance probes ray-traced on the CPU against box stand-ins for the geometry (`crates/simbiguity-render/src/probes/gi_scene.rs`), a 4×3×4 grid of 48 rays each in the flagship room. That is low-frequency only, and `docs/realism/house.md` names wall and ceiling bounce light as the house's remaining error. Hyper-real games get their look from light that bounces off real geometry and shows colour bleeding, soft corner darkening and glossy reflections. This plan traces rays on the GPU against the real triangles.

## Key Decisions

- GPU ray tracing in compute shaders against a triangle BVH of the scene (the photo-mode packing already builds one), refit for moving objects.
- ReSTIR GI for diffuse bounce (reservoir reuse across pixels and frames) plus ray-traced glossy reflections, followed by a spatiotemporal denoiser (SVGF-style), at a fraction of a ray per pixel per frame.
- Probes stay as the far-field and fallback cache, now traced against real triangles on the GPU instead of boxes.
- WebGL2 keeps today's probe-based look; WebGPU gets the ray-traced one.
- Validated against the path tracer on the realism board; the house and flagship room floors tighten.

## Implementation

### 1. Scene BVH on the GPU

**File**: `crates/simbiguity-render/src/trace/gpu_pack.rs`

Live upload and refit for animated scenes.

### 2. ReSTIR GI and reflections

**New file**: `site/js/shaders/wgsl/restir_gi.wgsl`

Initial sampling, temporal and spatial reuse, shading.

### 3. Denoiser

**New file**: `site/js/shaders/wgsl/denoise.wgsl`

Temporal accumulation with variance-guided à-trous filtering, using the TAA velocity buffers.

### 4. Probes on real geometry

**File**: `crates/simbiguity-render/src/probes/gi_scene.rs`

Trace probe rays against triangles (GPU path), keep box proxies only for WebGL2.

## Reused existing code

- `crates/simbiguity-render/src/trace/gpu_pack.rs`, `xtask/src/webgpu_bvh.rs` (BVH build and packing)
- `site/js/shaders/pathtrace.wgsl` (GPU traversal and BSDF code)
- `crates/simbiguity-render/src/probes` (probe grid, octahedral encoding)
- `docs/webgpu-report.md` (ReSTIR GI + SVGF recommendation)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `house_flip_vs_reference_webgpu` | ≤ 0.08 | — | target | today's floor is 0.15 |
| `flagship_room_flip_vs_reference_webgpu` | ≤ 0.05 | — | target | today's floor is 0.09 |
| `restir_gi_converges_to_path_tracer` | ≤ 0.03 | — | target | FLIP after 64 still frames |
| `gi_frame_cost_webgpu` | ≤ 4 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- Sunlight through a window bouncing coloured light onto a ceiling
- A red sofa bleeding colour onto a white wall
- Moving a lamp and seeing bounce light follow within a few frames
- Glossy floor reflecting the room