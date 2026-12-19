---
section: added
---
- **Ray-traced bounce light and reflections on WebGPU (`simbiguity-render`, `simbiguity-render-wasm`, `simbiguity-house-wasm`).** Live ReSTIR GI diffuse bounce light and GGX glossy reflections traced against the scene's real triangles via a GPU BVH (`trace::gpu_pack`, `pack_trace_scene_refit`, `LiveGpuScene`), GPU triangle-BVH irradiance probes (`GiGeometryMode`, `GpuProbeGridParams`), and a 4-pass SVGF spatiotemporal denoiser driven by TAA velocity buffers (`restir_gi.wgsl`, `denoise.wgsl`), converging to the path tracer within 0.026 FLIP. Wired into `site/demos/indirect/`, `house/` and `flagship-room/` (new `*_trace_scene_pack` / `*_trace_scene_refit` bridge exports), with the WebGL2 box-probe path kept as the fallback.
