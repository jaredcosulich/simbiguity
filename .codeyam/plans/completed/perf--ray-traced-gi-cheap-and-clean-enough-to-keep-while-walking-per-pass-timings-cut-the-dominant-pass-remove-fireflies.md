---
title: "perf -- Ray-traced GI cheap and clean enough to keep while walking: per-pass timings, cut the dominant pass, remove fireflies"
mode: ui
createdAt: "2026-12-21T20:06:42Z"
prefix: "perf"
order: 5
source: manual
---

## Summary

Ray-traced bounce lighting (ReSTIR GI) in the Flagship Period Room is still too slow and too noisy to keep while you move. Measured on 2026-12-21 at v0.5.0 (WebGPU, Apple Metal, 1680×1050 canvas), the HUD showed **157 ms of GI time** per full-quality still frame and a 165 ms frame. So the governor has to drop to probe GI as soon as you move. At the reduced-samples rung, the walls and dresser showed bright speckle (fireflies) that the denoiser did not remove. Real-time engines run diffuse ray-traced GI in a few milliseconds for a scene of this size (66k triangles), so 157 ms points to a specific cost (traversal, a pass running at too high a resolution, or too many samples) rather than a limit of the approach. This plan finds that cost from the per-pass timestamps, cuts it until ray-traced GI fits inside the walking budget, and removes the speckle.

## Key Decisions

- **Measure per pass first.** `startGiTimestampReadback` already resolves per-pass times (`perPassMs`). Show them in the HUD and the walk runner, and record a per-pass baseline in the plan's first commit. Every later change reports what it saved.
- **The likely suspects, in order:**
  - BVH traversal cost: node layout, stack depth, and any-hit on alpha surfaces.
  - The GI pass resolution at DPR 2: trace at GI scale relative to CSS pixels, not device pixels.
  - Spatial-reuse tap count.
  - Denoiser à-trous iterations run at full resolution.

  Choose fixes from what the timestamps show, not in advance.
- **Fireflies:**
  - Clamp each sample's luminance against the reservoir's running mean (a firefly clamp).
  - Feed the denoiser variance from `histMoments`, so it filters harder where samples disagree.
  - Never cut samples below what the denoiser can handle. A noisy rung should not exist.
- **The target:** ray-traced GI at the walking rung within 8 ms of GPU time, so the governor never needs probe GI on the reference Mac. Probe GI remains the fallback for weaker GPUs.
- **Treat realism as a guard.** The converged still image must stay within the board's FLIP tolerance.

## Implementation

### 1. Per-pass telemetry

**File**: `site/js/wgpu-restir-gi-state.js`

`startGiTimestampReadback` exposes `perPassMs`. Show it in the HUD via `site/demos/flagship-room/loop.js`, and record it in `scripts/browser-bench/walk-runner.js`.

### 2. Cut the dominant pass

**File**: `site/js/shaders/wgsl/restir_gi.wgsl`

Change whatever the timestamps implicate: traversal, resolution or reuse taps. Also `site/js/wgpu-restir-gi-passes.js` for dispatch sizes.

### 3. Firefly clamp and variance-guided denoise

**File**: `site/js/shaders/wgsl/denoise.wgsl`

Use the moments history to guide filtering, and clamp in the GI shade step.

## Reused existing code

- `startGiTimestampReadback`, `ensureGiTargets` and `selectGiResolution` in `site/js/wgpu-restir-gi-state.js` and `site/js/wgpu-restir-gi-layout.js`
- `formatGiBackendLabel` in `site/js/wgpu-gi-demo.js`
- The flagship walk runner in `scripts/browser-bench/walk-runner.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gi_gpu_ms_flagship_walking_rung` | ≤ 8 | — | target | reference Mac, from per-pass timestamps; 157 at full quality on 2026-12-21 |
| `gi_gpu_ms_flagship_full_quality` | ≤ 25 | — | advisory | still view, full quality |
| `gi_firefly_clamp_bounds_outlier` | 0 | 0 | required | a 1000× outlier sample is clamped to the reservoir bound |
| `flagship_walk_speckle_fraction` | ≤ 0.001 | — | target | fraction of walking-frame pixels over 4× their 5×5 neighbourhood median |
| `flagship_still_realism_flip` | ≤ 0.05 | — | target | must not regress |

## Scenarios to Demonstrate

- Per-pass GI timings shown in the HUD, before and after.
- Walking with ray-traced GI kept on: no speckle on walls or the dresser.
- Standing still: the image converges to today's quality or better.