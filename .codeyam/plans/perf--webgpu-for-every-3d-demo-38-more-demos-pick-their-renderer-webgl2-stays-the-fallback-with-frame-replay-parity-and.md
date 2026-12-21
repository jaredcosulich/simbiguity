---
title: "perf -- WebGPU for every 3D demo: 38 more demos pick their renderer, WebGL2 stays the fallback, with frame-replay parity and speed guards"
mode: ui
createdAt: "2026-12-21T21:10:51Z"
prefix: "perf"
order: 25
source: manual
dependsOn: ["perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during"]
---

## Summary

Only 13 of the 78 demos draw through WebGPU today: camera, caustics, circuit-3d, flagship-room, house, indirect, materials, rivers, sea, shadows, smoothness, walk and wildfire (2026-12-21 real-GPU survey, `body.dataset.rendererLabel`). Another 44 demos draw 3D or board views through the same Rust draw-command buffer but are hard-wired to WebGL2. They construct `WebGL2Executor.create(canvas.getContext("webgl2"))` themselves, so a visitor with WebGPU never gets it there.

The cause is not missing shaders. Every GLSL program in `site/js/shaders/` already has a WGSL twin in `site/js/shaders/wgsl/`. `wgpu-dispatch.js` handles every opcode that `webgl2-word-dispatch.js` handles (ops 1–41). What blocks each demo is the page wiring:

| Blocker | Demos | Count |
|---|---|---|
| Already WebGPU via `pickExecutor` | camera, caustics, circuit-3d, flagship-room, house, indirect, materials, rivers, sea, shadows, smoothness, walk, wildfire | 13 |
| **A. Mechanical swap:** one canvas, only `WebGL2Executor.create(gl)` | aurora, avalanche, breakage, caves, circuit-3d-parallel, clouds, dunes, evolution, films, flocks, frozen-lake, glaciers, granular, hands, hurricanes, imported-model, lava, lightning, material-library, mechanisms, moisture, orbits, quakes, softbodies, surf, wind, winter | 27 |
| **B. `?nofloat` / `floatTargets:false` pass-through** | air, landscape, night, obscura, sun, weather | 6 |
| **C. Raw-GL software-renderer probe** (`WEBGL_debug_renderer_info`) | fireflies, gaits | 2 |
| **D. GL-only executor API:** `flushAndAwaitFence(gl)` or `exec.getProgram(id)` | fluids (fence), forest (fence + `getProgram`), garden (`getProgram`) | 3 |
| **E. Multi-canvas or 2D board/plot panels, or a page another plan is rewriting** | analogies (3 canvases + fences), circuit-lab, circuit-puzzles, rc-charging, sandbox, physics | 6 |
| No executor at all (DOM, 2D canvas or chart only) | acoustics, ants, bioelectric, chemistry, ciphers, colour, epidemics, flames, hello-circuit, hemodynamics, learn, life, neurons, patterns, perception, rhythms, signals, thermal, tides, turbid, waves | 21 |

This milestone moves buckets A–D (38 demos) onto `pickExecutor`, which brings WebGPU to 51 of the 57 demos that use an executor. WebGL2 stays the automatic fallback, and `?webgpu=0` still forces it.

What the user sees: on a WebGPU browser, the aurora, landscape, forest, orbits and 34 other demos report "WebGPU" in their renderer readout and look the same as before. Two new automated guards back that up. One replays each demo's recorded frame through both renderers and compares the pictures; the other times both renderers on the same frame, interleaved, and checks WebGPU is no slower.

## Key Decisions

- **Every demo goes through `pickExecutor`; no demo constructs `WebGL2Executor` itself.** The demo passes its current WebGL attributes, `{ antialias: true, preserveDrawingBuffer: true }` for most, through `options.webglAttributes`, so the fallback path is byte-for-byte what ships today.
- **No new WGSL and no Rust changes.** Shader parity already exists: `p0/p1-p2-shader-parity.test.js` and `webgpu-renderer-parity.test.js` check all 34 WGSL shaders and 30 pipelines. Opcode parity was confirmed by reading `wgpu-dispatch.js` against `webgl2-word-dispatch.js`. If a migrated demo diverges, the cause is a bug in the WebGPU executor. It gets fixed there, not by special-casing the demo.
- **Backend-neutral helpers for the GL-only calls (bucket D).** `awaitExecutorIdle(exec)` uses `flushAndAwaitFence(exec.gl)` on WebGL2 and `device.queue.onSubmittedWorkDone()` on WebGPU. `prewarmProgram(exec, id)` uses `exec.getProgram(id)` on WebGL2 and `prewarmPipelines` / no-op on WebGPU. Both live in `renderer-select.js`; demos stop importing `gl-pace.js` directly.
- **Software detection uses `isSoftwareExecutor(exec)` (bucket C)**, which already understands WebGPU fallback adapters. This replaces the duplicated `WEBGL_debug_renderer_info` probes in `fireflies/demo.js` and `gaits/paddock-controller.js` (`resolveBackingScale`).
- **Parity uses record-and-replay, not two live page loads.** Sims advance on wall-clock rAF, so two page loads never draw the same simulation state.
  - A small proxy (`executor-recorder.js`) records one settled frame's uploads (`uploadMesh/Texture/HalfFloatTexture/MipChainTexture/Volume`) and its `execute` words from the live WebGL2 page.
  - The harness then replays that one recording through a fresh `WebGL2Executor` and a fresh `WebGPUExecutor` at 320×200 and scores FLIP with `scripts/shader-parity/flip-metric.js`.
  - This is deterministic by construction.
  - While recording, the proxy reports `supportedCompressedFormats()` as `[]`, so both replays get the same uncompressed mip chains from `texture-assets.js`.
- **The speed guard is a ratio, not milliseconds.** In the same page, the same recorded frame is replayed on both executors interleaved (ABAB, 30 pairs, after 10 warm-up frames each), and the guard asserts on the median wall+GPU ratio. This follows the `measure_interleaved_ratio` rule in CLAUDE.md. It runs only on a real adapter and skips under SwiftShader. The level is target.
- **The realism guard reuses the existing floors.** `scripts/realism/capture-demo.js` already accepts `--renderer webgpu`. For every migrated demo with a floor in `site/realism-floor.txt`, the WebGPU capture must score at or above the same floor.
- **Bucket E is a named follow-up, not part of this milestone.**
  - Board and plot views (circuit-lab, sandbox, circuit-puzzles, rc-charging) and analogies' three panels want one shared `GPUDevice` across canvases. Today `pickExecutor` requests a device per call, and these 2D panels gain nothing visible from WebGPU.
  - physics, analogies, sandbox and circuit-lab are being rewritten by `perf--fix-the-visibly-broken-demo-pages-analogies-blank-panel-circuit-lab-readouts-physics-page-sandbox-thermal-dt-and`.
  - Chart canvases (`chart-canvas.js` in flocks and garden) stay WebGL2; they are 2D plots.
- **Depends on the health sweep's ready signal.** Five migrated demos (aurora, avalanche, evolution, films, hurricanes) never set `body.dataset.ready`. The parity recorder waits on it, so `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during` lands first.
- **No new downloads.** When WebGPU is active, the page loads `shaders/wgsl/*.wgsl` instead of the GLSL: `pbr.wgsl` is 93.7 KB against `pbr.frag` at 104.7 KB. A guard asserts no `.frag`/`.vert` is fetched on the WebGPU path.

## Implementation

### 1. Backend-neutral idle and prewarm helpers

**File**: `site/js/renderer-select.js`

- Add `export async function awaitExecutorIdle(exec, opts)`. On WebGL2 it delegates to `flushAndAwaitFence(exec.gl, opts)` from `gl-pace.js`. On WebGPU it awaits `exec.device.queue.onSubmittedWorkDone()`, raced against the same `timeoutMs`.
- Add `export function prewarmProgram(exec, id)`. On WebGL2 it calls `exec.getProgram(id)`; on WebGPU it calls `exec.prewarmPipelines?.()` once.
- Re-export both from `site/js/engines/bridge.js` next to `pickExecutor`.
- Unit tests go in `site/js/renderer-select.test.js` with fake executors, as the existing `pickExecutor` tests do.

### 2. Migrate the 27 mechanical demos (bucket A)

**File**: `site/demos/aurora/demo.js`

The same edit applies in `avalanche/demo.js`, `breakage/demo.js`, `caves/demo.js`, `circuit-3d-parallel/demo.js`, `clouds/demo.js` (`init3dViewport`), `dunes/demo.js`, `evolution/demo.js`, `films/demo.js`, `flocks/demo.js`, `frozen-lake/demo.js`, `glaciers/demo.js`, `granular/demo.js`, `hands/demo.js`, `hurricanes/demo.js`, `imported-model/demo.js`, `lava/demo.js`, `lightning/demo.js`, `material-library/demo.js`, `mechanisms/demo.js`, `moisture/demo.js`, `orbits/demo.js`, `quakes/demo.js`, `softbodies/demo.js`, `surf/demo.js`, `wind/demo.js` and `winter/demo.js`.

- Replace `canvas.getContext("webgl2", attrs)` + `WebGL2Executor.create(gl)` with `pickExecutor(canvas, { webglAttributes: attrs })`.
- Any page with an `#r-renderer` slot gets the label from `exposeRendererBackend` automatically.
- `quakes/demo.js` keeps its "no GL → null executor" branch by catching the `pickExecutor` rejection.

### 3. Migrate buckets B, C and D (11 demos)

**File**: `site/demos/forest/demo.js`

The same pattern applies in `air/demo.js`, `landscape/demo.js`, `night/demo.js`, `obscura/demo.js`, `sun/demo.js`, `weather/demo.js`, `fireflies/demo.js`, `gaits/paddock-controller.js`, `fluids/demo.js`, `garden/demo.js`, `forest/viewport.js` and `forest/worker-playback.js`.

- **B:** pass `floatTargets: state.noFloat ? false : undefined`. `pickExecutor` already forces WebGL2 when `floatTargets === false`.
- **C:** `resolveBackingScale(gl, dpr)` becomes `resolveBackingScale(exec, dpr)` using `isSoftwareExecutor`. The fireflies inline probe is replaced the same way.
- **D:** `flushAndAwaitFence(gl)` becomes `awaitExecutorIdle(exec)`, and `exec.getProgram(id)` becomes `prewarmProgram(exec, id)`.

### 4. Frame recorder for backend parity and timing

**New file**: `site/js/executor-recorder.js`

- `recordExecutor(exec)` returns a proxy that forwards every call and keeps the most recent frame: all uploads since creation, keyed by id with the last write winning, plus the last `execute`/`executePaced` word buffer. It reports `supportedCompressedFormats()` as `[]`.
- `replayRecording(rec, exec)` uploads, then executes.
- The `?record` URL flag makes `pickExecutor` wrap its result, so no demo code changes.
- Tests go in `site/js/executor-recorder.test.js`: replaying into a fake executor reproduces the call sequence exactly.

### 5. Parity, fallback and speed guards over every migrated demo

**File**: `site/integration/webgpu-renderer-parity.test.js`

- Add `webgpu_demo_frames_match_webgl2`. For each of the 51 `pickExecutor` demos, it loads `/demos/<slug>/?embed&webgpu=0&record`, waits for `dataset.ready` via `readDemoFramesInPage` (`scripts/realism/capture-demo.js`), pulls the recording, replays it on both backends at 320×200 and asserts FLIP mean ≤ 0.02.
- Add `webgpu_demo_frame_cost_ratio`: interleaved replay timing, median ratio ≤ 1.10.
- Add `webgpu_fallback_every_migrated_demo`, which generalises `checkDemoFallbackAndOverrides` (`scripts/shader-parity/wgsl-runner.js`) to take a demo list.
- New helpers go in `scripts/shader-parity/wgsl-runner.js` next to `compareFlagshipDemosWebGpuVsWebGl2`. The demo list is derived by scanning `site/demos/*/` for `pickExecutor`, not hand-kept.

### 6. Inventory ratchet

**New file**: `site/js/demo-backend-inventory.test.js`

- `every_3d_demo_picks_its_executor` scans `site/demos/**/*.js` (excluding tests) for `WebGL2Executor.create(` and `getContext("webgl2"`.
- It asserts the set of demos still doing so equals the bucket-E allowlist: analogies, circuit-lab, circuit-puzzles, physics, rc-charging, sandbox.
- A new demo that hard-wires WebGL2 fails. A follow-up that migrates one of the six must shrink the list.

## Reused existing code

- `pickExecutor`, `isSoftwareExecutor`, `exposeRendererBackend` and `parseRendererOverride` in `site/js/renderer-select.js`, from the completed plan `a-webgpu-renderer-for-the-live-3d-view-at-parity-with-webgl2-which-stays-as-the-fallback`.
- `WebGPUExecutor` (`site/js/webgpu-executor.js`): `executePaced` (via `site/js/wgpu-pace.js`), `readCanvasRgba`, `enableReadback`, `prewarmPipelines`.
- `flushAndAwaitFence` in `site/js/gl-pace.js`.
- `computeFlipRgba` in `scripts/shader-parity/flip-metric.js`, plus `compareFlagshipDemosWebGpuVsWebGl2`, `checkDemoFallbackAndOverrides` and `startSiteServer` in `scripts/shader-parity/wgsl-runner.js`.
- `readDemoFramesInPage` and `buildDemoCaptureUrl` (already backend-aware) in `scripts/realism/capture-demo.js`.
- `site/realism-floor.txt` floors, extended to more demos by `perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them`.
- The ready signal from `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_3d_demo_picks_its_executor` | ≤ 6 | 0 | required | demos still calling `WebGL2Executor.create` directly; down from 44 |
| `webgpu_demo_frames_match_webgl2` | ≤ 0.02 | — | target | FLIP mean per demo, recorded frame replayed on both backends at 320×200, 51 demos |
| `webgpu_fallback_every_migrated_demo` | 51 | 0 | required | demos that render on WebGL2 with `navigator.gpu` hidden and zero page errors |
| `webgpu_demo_frame_cost_ratio` | ≤ 1.10 | — | target | median WebGPU/WebGL2 replay cost, interleaved, real adapter only |
| `webgpu_demo_ready_delta_ms` | ≤ 150 | — | advisory | readyMs WebGPU minus WebGL2 per demo; WebGPU demos measured 132–231 ms |
| `webgpu_demo_fetches_no_glsl` | 0 | 0 | target | `.frag`/`.vert` requests on the WebGPU path |
| `webgpu_demo_realism_floor_held` | ≥ 0 | — | target | WebGPU capture score minus `realism-floor.txt` floor, per floored demo |
| `await_executor_idle_resolves_on_both_backends` | 1 | 0 | required | unit test with fake GL fence and fake `onSubmittedWorkDone` |
| `prewarm_program_is_safe_on_both_backends` | 1 | 0 | required | GL calls `getProgram`, WebGPU never throws |
| `recorder_replay_reproduces_calls` | 0 | 0 | required | differing calls between the recorded and replayed sequence |

## Scenarios to Demonstrate

- The aurora demo on a WebGPU browser, with the renderer readout showing "WebGPU" and the same picture as before.
- The same demo with `?webgpu=0`, showing "WebGL2" and an unchanged picture.
- landscape with `?nofloat`, falling back to WebGL2 with the float-free path, as today.
- forest on WebGPU after a worker-driven frame (the fence replaced by `awaitExecutorIdle`).
- gaits on a software adapter dropping the backing scale to 0.6 via `isSoftwareExecutor`.
- The parity report listing all 51 demos with FLIP and frame-cost ratio, and the six bucket-E demos marked "WebGL2 by design (follow-up)".