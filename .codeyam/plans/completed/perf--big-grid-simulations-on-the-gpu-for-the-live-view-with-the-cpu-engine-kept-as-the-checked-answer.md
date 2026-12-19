---
title: "perf -- Big grid simulations on the GPU for the live view, with the CPU engine kept as the checked answer"
mode: ui
createdAt: "2026-12-17T14:08:26Z"
prefix: "perf"
source: manual
dependsOn: ["a-webgpu-renderer-for-the-live-3d-view-at-parity-with-webgl2-which-stays-as-the-fallback", "perf--measure-every-demo-s-speed-in-the-browser-per-demo-step-encode-and-frame-time-gated-by-ratio-budgets"]
---

## Summary

Run the big grid simulations on the graphics card for the live demos. GPU compute can step 512²–2048² grids in well under a millisecond, which is how hyper-real games afford detailed oceans, water and fire. No simulation runs on the GPU today; WebGPU is used only for photo-mode path tracing. The owner has decided that exact replay matters for tests, not for the hyper-real view, so the live view may use GPU versions while each engine keeps its CPU version as the checked answer.

## Key Decisions

- The CPU engine stays canonical: tests, replay, puzzles and native libraries use it. The GPU version is a display path, validated by tests that run both from the same initial state and compare within a stated tolerance over a fixed number of steps.
- Start with the engines where scale shows most: ocean spectrum and FFT, shallow water (rivers and floods), reaction-diffusion (morphogenesis), wildfire spread, and caustics.
- WGSL compute shaders run on the WebGPU device shared with the WebGPU renderer, so results stay on the GPU and feed rendering without readback.
- Each demo shows which path it is using, and falls back to the CPU engine when WebGPU is missing.

## Implementation

### 1. GPU compute host

**New file**: `site/js/gpu-sim.js`

Pipelines, double-buffered storage textures, fixed-step dispatch, and the hand-off to the renderer.

### 2. First kernels

**New file**: `site/js/shaders/wgsl/ocean_fft.wgsl`

Ocean spectrum and FFT; then `shallow_water.wgsl`, `reaction_diffusion.wgsl`, `wildfire.wgsl`, `caustics.wgsl`.

### 3. CPU–GPU agreement tests

**New file**: `xtask/src/gpu_sim_parity.rs`

Run both paths in headless Chrome and compare fields.

## Reused existing code

- `crates/simbiguity-waves`, `crates/simbiguity-rivers`, `crates/simbiguity-morphogenesis`, `crates/simbiguity-wildfire`, `crates/simbiguity-optics` (CPU references)
- `site/js/webgpu-photo-session.js` (WebGPU device handling)
- WebGPU renderer from its own plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gpu_ocean_matches_cpu` | ≤ 1e-3 | — | target | relative RMS height difference after 600 steps |
| `gpu_shallow_water_conserves_mass` | 0 | 1e-4 | required | relative mass change |
| `gpu_ocean_1024_step_cost` | ≤ 1 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- Ocean at 1024² on the GPU next to 256² on the CPU
- River flood at high resolution
- Browser without WebGPU falling back to the CPU engine