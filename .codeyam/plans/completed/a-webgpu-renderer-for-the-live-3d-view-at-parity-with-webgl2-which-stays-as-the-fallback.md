---
title: "A WebGPU renderer for the live 3D view at parity with WebGL2, which stays as the fallback"
mode: ui
createdAt: "2026-12-17T14:08:15Z"
source: manual
---

## Summary

Add a WebGPU renderer for the live 3D view, keeping WebGL2 as the fallback. Film-quality bounce light and reflections need compute shaders and storage buffers that WebGL2 does not have; `docs/webgpu-report.md` concluded that ReSTIR GI with denoising needs a WebGPU raster path. This plan builds that path to parity with today's look, so later plans can add ray-traced lighting and GPU simulation on top. Browsers without WebGPU keep the current renderer unchanged.

## Key Decisions

- Replay the same draw-command buffer that `commands.rs` produces, so Rust scene code does not change; only the executor gains a WebGPU backend next to `site/js/webgl2-executor.js`.
- Port shaders to WGSL from the GLSL in `site/js/shaders/`, keeping the Rust shader models as the shared truth; extend the shader-parity tests so each WGSL shader is checked against the same Rust model as its GLSL twin.
- Feature parity first: the realism board must score the WebGPU frame within a small margin of the WebGL2 frame before anything new is added.
- Choose the backend at load (`navigator.gpu` present and adapter acquired), with a URL override like the existing `?simd=0`.
- Hand-written WGSL and ES modules only, no bundler or npm, per the project rules.

## Implementation

### 1. WebGPU executor

**New file**: `site/js/webgpu-executor.js`

Device setup, resource tables, pipeline cache, and replay of the command buffer.

### 2. WGSL shaders

**New file**: `site/js/shaders/wgsl/pbr.wgsl`

Port `pbr.frag` and the passes (shadows, GTAO, SSR, TAA, bloom, tone map, clouds, air) one by one.

### 3. Backend choice

**File**: `site/js/engines/bridge.js`

Pick the executor; expose the choice on the page for screenshots and bug reports.

### 4. Parity tests

**File**: `docs/shader-parity-report.md`

Extend the parity harness to WGSL.

## Reused existing code

- `crates/simbiguity-render/src/commands.rs` (draw-command buffer)
- `site/js/webgl2-executor.js`, `site/js/gl-ops.js` (reference for replay semantics)
- `site/js/webgpu-photo.js`, `site/js/webgpu-photo-session.js` (existing WebGPU device handling)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `webgpu_frame_matches_webgl2` | ≤ 0.02 | — | target | FLIP per flagship demo |
| `webgpu_fallback_when_unavailable` | 1 | — | required | demo renders with WebGL2 when WebGPU is missing |
| `webgpu_house_frame_p99` | ≤ 16.7 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- Every flagship demo on WebGPU and on WebGL2 side by side
- Browser without WebGPU falling back cleanly
- URL override forcing each backend