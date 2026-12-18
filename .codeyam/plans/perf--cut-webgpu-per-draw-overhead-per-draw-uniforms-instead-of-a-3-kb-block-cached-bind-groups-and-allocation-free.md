---
title: "perf -- Cut WebGPU per-draw overhead: per-draw uniforms instead of a 3 KB block, cached bind groups and allocation-free command decode"
mode: ui
createdAt: "2026-12-18T23:12:38Z"
prefix: "perf"
source: manual
---

## Summary

The WebGPU executor (`site/js/`) does too much work per draw call. In `recordWgpuDraw`, each draw calls `stampUniformMeta`, which copies the program's entire uniform bank (`UNIFORM_STRIDE_BYTES` = 3,072 bytes) into the frame slab. With 2,684 draws in a Flagship Period Room frame, the browser writes about 8 MB with `queue.writeBuffer` every frame. Each draw also calls `buildGroup1BindGroup`, which runs `device.createBindGroup` once per draw, roughly 2,700 times a frame. Both costs scale with draw count and dominate JS frame time in every 3D demo, not only the flagship. This plan makes the per-draw cost proportional to what actually changes per draw.

## Key Decisions

- **Split uniforms into per-frame/per-pass and per-draw groups.** Per-draw data is the model matrix, material vec4s and meta, about 128–256 bytes. Per-pass data such as view-proj, lights, cascades, sky SH, camera, atmosphere and baked parameters is written once per pass into its own uniform buffer or slot. This changes the WGSL binding layout (`wgpu-uniforms.js` LAYOUT plus the shaders), so the WGSL shader-parity tests in `scripts/shader-parity` must stay green.
- **Bind-group cache.** Key group-1 bind groups by (layout family, the tuple of texture/view identities) and keep them in a `Map`/`WeakMap`, invalidating when a texture or target is re-created. The demo binds only a few dozen distinct texture sets.
- **Avoid per-draw `setPipeline`, `setViewport` and `setVertexBuffer` when the value is unchanged.** Track the last-set values on the pass.
- **Decode without allocations.** `decodeCommands` currently builds one object per command and runs `f32.slice` for every mat4 and vec4 (more than 5,000 a frame). Dispatch straight from the word stream, or decode into reused structures. This is the same per-command overhead in a second place, and it is needed for the WebGL2 path too.
- **Keep WebGL2 at parity.** Check `webgl2-executor.js` for the same pattern of re-sending every uniform per draw, and cache uniform locations and values. It stays the fallback renderer.

## Implementation

### 1. Uniform layout split

**File**: `site/js/wgpu-uniforms.js`

Define a per-draw block and a per-pass block, and have `stampUniformMeta` write only the per-draw block. Update the WGSL shaders under `site/js/shaders/wgsl/` to read from two bindings.

### 2. Bind-group cache

**File**: `site/js/wgpu-bindgroups.js`

Memoize the result of `buildGroup1BindGroup`, and clear the cache wherever the targets or textures it references are destroyed (`deleteWgpuTarget` and texture re-uploads).

### 3. Redundant state elision

**File**: `site/js/wgpu-bindgroups.js`

`recordWgpuDraw` skips repeated `setPipeline`, `setViewport` and `setVertexBuffer`/`setIndexBuffer` calls.

### 4. Allocation-free decode

**File**: `site/js/command-decode.js`

Add a streaming dispatch path that reads the word stream directly. Keep `decodeCommands` for tests and tools.

### 5. Measurement

Use `scripts/browser-bench-runner.js` (`--demo flagship-room`) to record JS time per frame before and after. Add a Node unit test that counts `createBindGroup` calls and bytes written per frame against a fake device.

## Reused existing code

- `recordWgpuDraw` and `buildGroup1BindGroup` in `site/js/wgpu-bindgroups.js`
- `stampUniformMeta` and `UNIFORM_STRIDE_BYTES` in `site/js/wgpu-uniforms.js`
- `flushFrameEncoder` in `site/js/wgpu-dispatch.js`
- `decodeCommands` in `site/js/command-decode.js`
- `scripts/browser-bench-runner.js` and its helpers in `scripts/browser-bench/`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `uniform_bytes_written_per_flagship_frame` | ≤ 1000000 | — | target | currently about 8.2 MB |
| `create_bind_group_calls_per_steady_state_frame` | ≤ 10 | — | target | currently about 2,700 |
| `decode_allocates_no_per_command_objects` | 0 | — | target | streaming dispatch path |
| `flagship_js_frame_ms_ratio` | ≤ 0.4 | — | advisory | JS executor time after/before, from the browser bench |
| `flagship_realism_flip_unchanged` | ≤ 0.01 | — | target | FLIP of the default flagship view against the pre-change capture: speed must not cost realism |

## Scenarios to Demonstrate

- Flagship room on WebGPU: the picture is identical (FLIP against the pre-change capture ≤ 0.01) and JS frame time is much lower.
- Another 3D demo, such as the foyer or circuit-3d, renders identically.
- WebGL2 fallback (`?renderer=webgl2`) renders identically and is faster.
- Resizing the window re-creates targets, so the bind-group cache invalidates correctly with no stale views.