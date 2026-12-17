---
title: "Realism you can see: score every flagship demo at full resolution against a high-sample reference, including detail and stability"
mode: backend
createdAt: "2026-12-17T14:08:15Z"
source: manual
---

## Summary

Make the realism score able to see what separates our demos from Flight Simulator or GTA VI: fine detail. Today `xtask realism` compares a CPU model of the shaders against the path tracer at 128×80 pixels and 16 samples per pixel, and skips the outdoor and instanced scenes (sea, landscape, forest, fireflies, clouds, caustics). At that size a 64-pixel wall texture, a lollipop tree or a shimmering horizon all score the same as a photograph would. This plan scores the real GPU frame at full resolution against a high-sample reference rendered by the WebGPU path tracer, covers every flagship 3D demo, and adds per-demo detail and stability measures. Every later realism plan reports its gain on this board.

## Key Decisions

- Score the frame the browser actually draws (captured from the WebGL2 canvas in headless Chrome), not only the Rust CPU model. The CPU-model comparison stays as a fast unit-level check.
- Render references with the WebGPU path tracer (`site/js/webgpu-photo.js`, `pathtrace.wgsl`, FLIP 0.019 against the CPU tracer per `docs/webgpu-report.md`) at 1280×720 and at least 1024 samples per pixel. The CPU tracer would take hours per frame at that size.
- Teach the path tracer the geometry it skips today (instanced trees, grass, impostors, the ocean surface, terrain clipmap) so outdoor scenes get a reference instead of no score.
- Add three measures FLIP alone misses: high-frequency detail energy (texture and geometric detail the reference has and the frame lacks), temporal stability (frame-to-frame flicker on a still camera), and a "looks-like-CG" plausibility list (unlit surfaces, constant-ambient shading, texture repetition).
- Keep `site/realism-floor.txt` as the ratchet, with one row per demo per measure; floors only tighten.

## Implementation

### 1. GPU frame capture harness

**File**: `xtask/src/realism_demos.rs`

Add a mode that opens each flagship demo in headless Chrome at a fixed camera and time, waits for temporal accumulation to settle, and reads back the HDR frame before tone mapping plus the tone-mapped output.

### 2. High-resolution WebGPU references

**File**: `site/js/webgpu-photo.js`

Add a reference mode driven by the harness: fixed seed, sample count and resolution, writing a float image. Extend the scene packing (`xtask/src/webgpu_pack.rs`, `crates/simbiguity-render/src/trace/gpu_pack.rs`) for instances, alpha-tested foliage, terrain and the ocean surface.

### 3. New measures

**File**: `crates/simbiguity-reference/src/flip.rs`

Keep FLIP; add detail-energy (band-pass difference between frame and reference) and temporal stability (mean per-pixel change over N still frames) in a new module next to it.

### 4. Coverage of every flagship demo

**File**: `site/realism-floor.txt`

Add rows for sea, landscape, forest, fireflies, clouds and caustics, set from the first measurement. Publish the board on the status page beside the bench section.

## Reused existing code

- `xtask/src/realism.rs`, `xtask/src/realism_checks.rs`, `xtask/src/realism_breakdown.rs` (per-pass error breakdown)
- `crates/simbiguity-reference/src/flip.rs` (FLIP metric)
- `site/js/webgpu-photo.js`, `site/js/shaders/pathtrace.wgsl` (GPU path tracer)
- `site/js/home/featured.js` (the flagship demo list)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `realism_reference_resolution` | >= 1280 | — | target | reference width in pixels |
| `realism_reference_samples` | >= 1024 | — | target | samples per pixel |
| `realism_scores_every_flagship_demo` | 0 | — | target | flagship demos with no score |
| `realism_gpu_frame_matches_cpu_model` | ≤ 0.03 | — | advisory | FLIP between captured GPU frame and CPU model |

## Scenarios to Demonstrate

- Status page realism board with every flagship demo, its FLIP, detail and stability scores
- Side-by-side frame vs reference for the house and the forest
- A demo with a deliberately lowered texture size scoring worse on detail energy