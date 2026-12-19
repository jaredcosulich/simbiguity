---
section: added
---
- **Live WebGPU renderer at parity with WebGL2 (`site/js/webgpu-executor.js`, `site/js/shaders/wgsl/`, `site/js/renderer-select.js`).** A WebGPU executor replays the unchanged `simbiguity-render` command buffer with 35 hand-written WGSL shaders covering all 30 programs under core WebGPU 1.0 limits, chosen automatically with WebGL2 as the fallback (`?renderer=webgl2|webgpu`, `?webgpu=0/1`) across the flagship demos (`site/demos/flagship-room/`, `house/`, `indirect/`, `walk/`, `materials/`, `shadows/`, `camera/`, `circuit-3d/`); a headless Dawn parity suite measures 0.00015–0.0089 FLIP against WebGL2 across nine demos (`docs/shader-parity-report.md`).
