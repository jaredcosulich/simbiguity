---
title: "perf -- Make live ray-traced bounce light affordable: measure it, half-resolution GI, amortise when still and refit only moving geometry"
mode: ui
createdAt: "2026-12-18T23:12:38Z"
prefix: "perf"
source: manual
---

## Summary

On WebGPU, the Flagship Period Room runs live ray-traced bounce lighting (ReSTIR GI, in `site/js/wgpu-restir-gi*.js` and `site/js/shaders/wgsl/restir_gi.wgsl`). It runs every frame at up to `MAX_NATIVE_GI_PIXELS` (921,600 px), over an 8.3 MB BVH, followed by a denoiser. When the breeze is on, the demo also refits and re-uploads the trace scene every frame (`syncDemoRtGi(..., "refit")` inside `onBeforeDraw` in `demo.js`, 22 ms natively). **Measured on 2026-12-19, this is the dominant cost of the demo, so run this plan first among the flagship speed plans.** In headless Chrome on the reference Mac (WebGPU, Apple Metal, 1680×1050 canvas), the default page took **36.5 s** to reach `dataset.ready`, its frame-time readout showed **645 ms**, and a 5 s walk ran at about 27 fps with hitches up to 1.6 s. The same page with `?gi=probes` (probe GI instead of ray-traced GI) was ready in **2.1 s**, read **39 ms**, and walked at **58 fps** (p95 16.8 ms, worst frame 50 ms). Most of the load time is the 16 serial settle frames in `settleDemoRtGi`, at about 0.6 s each. The 4 ms target below is roughly 150× under today's cost. This plan confirms that split with GPU timestamps, then makes GI cost scale sensibly: lower GI resolution, temporal amortisation, and cheaper refits.

## Key Decisions

- **Measure first.** The engine already has GPU timestamps (`lastGiGpuMs`, `giEngine.startTimestampReadback`). Surface them in the demo HUD and in the browser bench, so a decision rests on numbers. The whole-page A/B (default vs `?gi=probes`, numbers in the Summary) already shows GI is about 94% of frame time. The timestamps split that cost between the trace, the denoiser and the refit.
- **Settle cost scales with GI cost.** Each settle frame costs one full GI frame, so every millisecond saved here also comes off load time 16 times over, until the first-picture plan makes the settle progressive.
- **Trace GI at half resolution by default, upsampled with the existing denoiser.** Diffuse bounce light is low-frequency. Native resolution stays available through `#giScale=1`.
- **Amortise.** When the camera and scene are still, the reservoirs have converged, so drop to tracing a fraction of pixels per frame (a checkerboard or 1-in-4). Return to full rate on motion.
- **Refit only the moving geometry.** The breeze refit should update the curtain's BVH subtree, not repack everything. The refit should also be throttled to every other frame and run in the frame scheduler, not inside every draw.
- **Treat realism as a guard.** The realism score (FLIP against the reference) for the room must not regress beyond the board's tolerance.

## Implementation

### 1. Measurement

**File**: `site/js/wgpu-gi-demo.js`

`formatGiBackendLabel` already formats the GI time in milliseconds. Make sure the flagship HUD shows it, and have the browser bench record it.

### 2. GI resolution scale

**File**: `site/js/wgpu-restir-gi-passes.js`

`ensureGiTargets` allocates at the scaled size, and the final shading or denoise pass upsamples with depth and normal guidance.

### 3. Temporal amortisation when still

**File**: `site/js/wgpu-restir-gi.js`

Track camera and scene motion, and dispatch a subset of pixels when still.

### 4. Cheaper breeze refit

**File**: `crates/simbiguity-render-wasm/src/flagship/photo.rs`

`render_flagship_trace_scene_refit` / `sync_scene` refit only the dirty nodes. The JS side throttles the call.

## Reused existing code

- `syncDemoRtGi`, `settleDemoRtGi` and `readGiOptsFromLocation` in `site/js/wgpu-gi-demo.js`
- `MAX_NATIVE_GI_PIXELS` in `site/js/wgpu-restir-gi-layout.js`
- `render_flagship_trace_scene_refit` in `crates/simbiguity-render-wasm/src/flagship/photo.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gi_gpu_ms_flagship_default` | ≤ 4 | — | advisory | GI GPU time per frame on the reference Mac |
| `flagship_frame_ms_default_webgpu` | ≤ 50 | — | target | page frame-time readout, default URL, reference Mac; 645 measured 2026-12-19, 39 with `?gi=probes` |
| `flagship_ready_s_default_webgpu` | ≤ 5 | — | advisory | time to `dataset.ready`, default URL; 36.5 measured 2026-12-19, 2.1 with `?gi=probes` |
| `gi_half_res_target_pixels` | ≤ 230400 | — | target | a quarter of the native cap |
| `breeze_refit_ms` | ≤ 5 | — | target | native, curtain only |
| `flagship_realism_flip_after_gi_scale` | ≤ 0.05 | — | target | must not regress past the board tolerance |

## Scenarios to Demonstrate

- Standing still in the room on WebGPU: the GI converges, then costs very little.
- Walking: GI stays stable with no visible crawling.
- Breeze on: the curtain's bounce light updates without stutter.
- `#giScale=1` matches today's image.