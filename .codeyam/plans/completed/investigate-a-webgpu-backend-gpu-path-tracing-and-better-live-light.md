---
title: "Investigate a WebGPU backend: GPU path tracing and better live light"
mode: backend
createdAt: "2026-12-11T22:55:39Z"
source: manual
---

## Summary

simbiguity renders through WebGL2 alone (`site/js/webgl2-executor.js` replays the command stream from `crates/simbiguity-render/src/commands.rs`). WebGL2 has no compute shaders and guarantees only 16 texture units. That constrains what is practical in real time: path tracing on the GPU, high-quality dynamic global illumination, GPU particle and cloth simulation, and denoisers are all awkward or impossible.

The reference path tracer (`PhotoRenderer`) runs on the CPU in WASM, so a still frame takes far too long to converge to film quality in the browser. WebGPU is now shipped in the major browsers, and adds compute and storage buffers. This plan measures what a WebGPU executor would buy for realism on the reference machine (M2 Pro-class laptop or RTX 3060-class desktop, 1440p) and what it would cost, then recommends.

It is an investigation: a report, a small prototype and a proposed plan. No production rendering changes.

## Key Decisions

- **Keep the command-stream design.** Rust decides what to draw, and a backend replays it. A WebGPU executor would be a second replayer of the same words, so ask what new commands compute work would need.
- **Measure on real hardware,** not the headless software renderer, for anything about speed. SwiftShader numbers don't count here.
- **No build tools or npm packages.** WebGPU is called directly from plain JS, as WebGL2 is.

## What to find out

1. **Support and policy.** Which browsers and OS versions on the reference machines expose WebGPU with the features needed (timestamp queries, float32-filterable, storage textures)? What fallback is acceptable? `CLAUDE.md` says no low-end tiers for now.
2. **GPU path tracing for still frames.** Prototype a compute path tracer over the flagship room's BVH, ideally the same `TraceScene` data. Measure samples per second and time to FLIP ≤ 0.02 against the CPU reference at 1440p.
3. **Better dynamic GI.** Estimate what a compute-based approach (screen-space plus world-space radiance caching, or probe updates from real geometry) would score on the flagship room against live probes, as FLIP and frame cost.
4. **Cost.** How much of `webgl2-executor.js` and the shaders would need porting. The two-backend maintenance load. Whether shaders could be shared (WGSL against GLSL) or would be duplicated, and how the shader-parity tests would cover both.

## Output

- `docs/webgpu-report.md` with the measured numbers, the hardware used and a recommendation.
- If recommended, one proposed plan for the first production step, with acceptance values.

## Reused existing code

- `PhotoRenderer` in `crates/simbiguity-render/src/trace/photo.rs` and `TraceScene` in `crates/simbiguity-render/src/trace/scene.rs`
- `site/js/webgl2-executor.js` and `crates/simbiguity-render/src/commands.rs` (the command stream a second executor would replay)
- The headless-browser harness in `scripts/shader-parity/`, for correctness checks only

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `report_written` | 1 | exact | required | `docs/webgpu-report.md` with measured numbers and the hardware named |
| `gpu_still_frame_time_to_flip_002` | ≤ 10 s | — | advisory | seconds to FLIP ≤ 0.02 against the CPU reference, flagship room, 1440p, reference machine; report the measured value |
| `prototype_matches_cpu_reference` | ≤ 0.02 | — | target | FLIP of the converged GPU still against the CPU path tracer |

## Scenarios to Demonstrate

- The flagship room path-traced on the GPU, converging while the camera is still
- The same frame on the CPU path tracer for comparison, with timings