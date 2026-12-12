---
title: "Add WebGPU compute Photo Mode for GPU path-traced stills"
mode: backend
createdAt: "2026-12-12T15:58:50Z"
source: investigation
---

## Summary

From `docs/webgpu-report.md` (commit `a8f072be`), a plain-JS + WGSL WebGPU compute path tracer over `simbiguity`'s exact `TraceScene` data (`56,338` triangles, `34,255` SAH BVH nodes, `229` materials, `30` spectral Fresnel LUTs, `7.13 MiB` packed) matches CPU `PhotoRenderer` within **`FLIP = 0.0193` (≤ 0.02)** at `256 spp` on the flagship period room, with zero npm packages, zero build tools, and zero changes to the 34-file (`4,731` LOC) WebGL2 raster pipeline.

Because single-threaded CPU `PhotoRenderer` runs at `~27.2k samples/sec` (`135 s` per 1440p sample, `~4.8 hours` to `128 spp` where FLIP crosses `0.02`), moving still-frame path tracing onto a dedicated WebGPU compute sidecar delivers an estimated **500×–2,000× speedup** on reference GPUs (M2 Pro / RTX 3060) without incurring the 6–10 week cost or 2× shader-parity burden of porting the 29-program WebGL2 rasterizer.

This first production step promotes the investigation prototype (`scripts/webgpu-prototype/`) into a reusable WebGPU compute Photo Mode engine backed by a deterministic Rust `TraceScene` binary encoder, with automatic fallback to the existing CPU WASM `PhotoRenderer` whenever `navigator.gpu` is unavailable or only a software fallback adapter (`isFallbackAdapter === true`) is exposed.

## Key Decisions

- **Hybrid architecture (WebGPU compute sidecar alongside WebGL2 raster):** Keep `site/js/webgl2-executor.js` and all 34 GLSL shaders unchanged. Do not duplicate raster shaders in WGSL.
- **Rust owns the scene & BVH packing:** Add a deterministic `TraceScene::pack_gpu_scene()` encoder in `crates/simbiguity-render` (zero external dependencies, `#![no_std]` + `alloc`) that flattens `Bvh` nodes (32 bytes/node, 8-bin SAH) and triangles in leaf order, reusing the exact `TraceScene` materials, spectral Fresnel LUTs, `E_ss` LUT, and IES tables.
- **Zero build tools, zero npm packages, core WebGPU limits only:** `site/js/webgpu-photo.js` and `site/js/shaders/pathtrace.wgsl` run directly as browser ES modules using ≤ 8 storage buffers per compute stage and zero required optional features (`timestamp-query` used opportunistically for telemetry only; `float32-filterable` not required).
- **Honest hardware policy:** Automatically route to CPU `PhotoRenderer` if `!navigator.gpu`, `requestAdapter()` returns `null`, or `adapter.info.isFallbackAdapter === true` (never silently run SwiftShader WebGPU for end-user speed).
- **CI parity gate:** Keep headless Chromium Dawn/SwiftShader WebGPU parity testing in CI (`site/integration/webgpu-photo-parity.test.js`) strictly for **correctness** (FLIP ≤ 0.02 against CPU `PhotoRenderer`), never for speed.

## What to do

1. **Deterministic GPU `TraceScene` packer in `crates/simbiguity-render`:**
   - Expose read-only node/order iteration on `simbiguity_geometry::Bvh` (`nodes()` / `order()`) so `simbiguity-render` packs the *exact* existing BVH without rebuilding it.
   - Add `crates/simbiguity-render/src/trace/gpu_pack.rs` exporting `pack_trace_scene(&Scene, &TraceScene) -> Vec<u8>` (versioned `WGPT` binary layout, 16-byte aligned sections, deterministic byte-for-byte across platforms) with unit tests verifying header magic, alignment, round-trip bounds, and BVH ray parity against `TraceScene::intersect`.
2. **WASM bridge export (`crates/simbiguity-render-wasm`):**
   - Export `render_flagship_trace_scene_pack` / `_ptr` / `_len` (and matching exports on `materials`) over the existing `extern "C"` shared-memory ABI without exceeding `site/pkg-budget.txt`.
3. **Production WebGPU compute Photo Mode executor (`site/js/webgpu-photo.js` + `site/js/shaders/pathtrace.wgsl`):**
   - Promote `scripts/webgpu-prototype/pathtrace.wgsl` to `site/js/shaders/pathtrace.wgsl`, adding full `AnisoGgx` and `Subsurface` random-walk parity so all 9 `Bsdf` variants match CPU `PhotoRenderer`.
   - Implement `WebGpuPhotoExecutor` in `site/js/webgpu-photo.js` with progressive sample accumulation, direct canvas presentation (via a minimal fullscreen blit or `putImageData` swap), `timestamp-query` telemetry when available, clean device-lost handling, and automatic fallback detection (`supportsHardwareWebGpu()`).
4. **Headless WebGPU parity test & hardware benchmark:**
   - Promote `site/integration/webgpu-prototype.test.js` to `site/integration/webgpu-photo-parity.test.js` and run it in `.github/workflows/ci.yml` on headless Chromium Dawn/SwiftShader (correctness-only FLIP gate ≤ 0.02 on `flagship-room` Noon and Evening Lamplight).
   - Keep a zero-dependency hardware benchmark page (`site/demos/flagship/` Photo Mode toggle + telemetry readout) and record real M2 Pro and RTX 3060 `timestamp-query` timings in `docs/webgpu-report.md`.

## Reused existing code

- `TraceScene`, `PhotoRenderer`, `Bsdf`, and `Bvh` in `crates/simbiguity-render/src/trace/` and `crates/simbiguity-geometry/src/bvh.rs`
- `scripts/webgpu-prototype/{pathtrace.wgsl,webgpu-harness.js,runner.js}` (the validated prototype from `docs/webgpu-report.md`)
- `simbiguity_reference::flip` and `render_reference_with_seed` in `crates/simbiguity-reference/`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gpu_pack_is_deterministic` | 0 | exact | required | byte difference between two `pack_trace_scene` runs on the same `flagship-room` scene and seed |
| `webgpu_photo_matches_cpu_noon` | ≤ 0.02 | — | required | FLIP of converged WebGPU WGSL still (`256 spp`) vs CPU `PhotoRenderer` on `flagship-room` Noon (Dawn CI parity) |
| `webgpu_photo_matches_cpu_lamplight` | ≤ 0.02 | — | required | FLIP of converged WebGPU WGSL still (`256 spp`) vs CPU `PhotoRenderer` on `flagship-room` Evening Lamplight (MIS sphere lights + IES) |
| `webgpu_fallback_when_unavailable` | 1 | exact | required | `WebGpuPhotoExecutor` rejects software/missing adapters and falls back cleanly to CPU `PhotoRenderer` |
| `wasm_budget_within_limits` | 1 | exact | required | `site/pkg-budget.txt` remains green after adding `TraceScene` pack exports |
| `gpu_still_1440p_time_to_flip_002` | ≤ 10 s | — | advisory | real hardware `timestamp-query` seconds to FLIP ≤ 0.02 on RTX 3060 / M2 Pro at 1440p (`flagship-room`) |