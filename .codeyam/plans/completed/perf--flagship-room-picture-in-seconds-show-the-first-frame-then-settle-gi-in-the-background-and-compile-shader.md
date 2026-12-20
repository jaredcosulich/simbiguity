---
title: "perf -- Flagship room picture in seconds: show the first frame then settle GI in the background, and compile shader pipelines while loading"
mode: ui
createdAt: "2026-12-18T23:12:39Z"
prefix: "perf"
source: manual
---

## Summary

Opening the Flagship Period Room takes a long time before you can interact. After the room is built, `main()` in `site/demos/flagship-room/demo.js` awaits `settleDemoRtGi` (`site/js/wgpu-gi-demo.js`), which renders up to 16 full frames one after another. Each one waits for the GPU (`onSubmittedWorkDone`), and each is a full 2,684-draw frame, before `document.body.dataset.ready` is set and the surface textures start streaming. Every WebGPU render pipeline is also created synchronously with `device.createRenderPipeline` the first time a draw needs it (`getOrCreatePipeline` in `site/js/wgpu-pipelines.js`). The first frames therefore stall on shader compilation, and that compilation cannot overlap the WASM download or the room build. This plan gets a usable first picture on screen as early as possible and moves the remaining work into the background.

## Key Decisions

- **Show the first frame, then settle in the background.** Draw once and mark the page interactive. Let GI convergence continue at one frame per animation frame through the normal frame scheduler, cancelled by any user input. Deep-link and test captures that need converged GI keep the blocking path through `#giFrames=N`.
- **Start texture streaming right away.** Call `surfaces.start()` in parallel with settling, not after it.
- **Prewarm pipelines asynchronously.** As soon as the device exists, while the WASM and models are still loading, compile every pipeline variant the first frame will need with `createRenderPipelineAsync`. Do this from a known variant list, or by encoding one frame early and collecting its keys. `getOrCreatePipeline` uses a ready pipeline when present and falls back to the synchronous create.
- **Show a loading readout** that names the current stage (downloading engine, building room, compiling shaders, first frame), so the wait is visible.

## Implementation

### 1. Progressive settle

**File**: `site/demos/flagship-room/demo.js`

Move `settleDemoRtGi` after `dataset.ready`, and run it through rAF. Start `surfaces.start()` earlier.

**File**: `site/js/wgpu-gi-demo.js`

Add a non-blocking settle mode (`settleDemoRtGiProgressive`) that steps one frame per rAF and is cancellable.

### 2. Async pipeline prewarm

**File**: `site/js/wgpu-pipelines.js`

Add `prewarmPipelines(exec, keys)` using `createRenderPipelineAsync`, keeping its promises in the pipeline cache.

**File**: `site/js/webgpu-executor.js`

Expose prewarm. Kick it off from `pickExecutor` or from `WebGPUExecutor.create`, so all demos benefit.

### 3. Load-stage readout

**File**: `site/demos/flagship-room/index.html`

Add a small status line that is updated at each stage.

## Reused existing code

- `settleDemoRtGi` in `site/js/wgpu-gi-demo.js`
- `createSurfaceController` in `site/js/surface-controller.js`
- `pickExecutor` in `site/js/renderer-select.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flagship_time_to_first_picture` | ≤ 2.5 s | — | advisory | cold load on the reference Mac, from the browser bench |
| `flagship_time_to_interactive` | ≤ 3 s | — | advisory | `dataset.ready` set |
| `progressive_settle_yields_between_frames` | 1 | 0 | required | at most one settle frame per rAF tick |
| `prewarm_covers_first_frame_pipelines` | 0 | 0 | target | synchronous pipeline creates during the first flagship frame |
| `flagship_realism_flip_unchanged` | ≤ 0.01 | — | target | FLIP of the default flagship view against the pre-change capture: speed must not cost realism |

## Scenarios to Demonstrate

- Cold load of the flagship room: the picture appears quickly and the lighting refines over the next fraction of a second.
- Moving during settling cancels it with no stutter.
- `#giFrames=16` capture still produces the same converged image.
- The WebGL2 fallback loads with no regression.