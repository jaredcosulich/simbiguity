---
section: added
---
- **Big grid simulations on WebGPU compute (`site/js/gpu-sim.js`, `site/js/shaders/wgsl/`).** Five WGSL compute kernels (ocean FFT, shallow water, reaction–diffusion, wildfire, caustics) drive the live `site/demos/sea/`, `rivers/`, `patterns/`, `wildfire/` and `caustics/` demos with zero-readback texture hand-off to the WebGPU renderer, a simulation-path badge, a 1024² GPU vs 256² CPU ocean compare mode, and automatic fallback to the CPU WASM engine, which stays the checked answer (`cargo run -p xtask -- gpu-sim-parity` confirms agreement, e.g. ocean within 1.9e-4 after 600 steps).
