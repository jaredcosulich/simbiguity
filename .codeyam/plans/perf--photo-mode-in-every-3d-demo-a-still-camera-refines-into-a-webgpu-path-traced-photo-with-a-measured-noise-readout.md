---
title: "perf -- Photo mode in every 3D demo: a still camera refines into a WebGPU path-traced photo with a measured noise readout"
mode: ui
createdAt: "2026-12-21T21:10:02Z"
prefix: "perf"
order: 28
source: manual
---

## Summary

Stop moving the camera in the flagship room, the indirect-light foyer, the materials bench or the walkable house, and about a fifth of a second later the picture starts refining into a path-traced photograph: the noise fades over a few seconds until it matches the reference renderer. A small readout says what is happening ("Photo: refining, 48 spp, noise 3.1 %", then "Photo: done, noise 1.9 % in 3.4 s"). Touch a key, drag or click and the live renderer is back on the very next frame. Today none of this happens on its own: the flagship has a manual "Photo Mode" button, and its HUD reads "Photo backend: Off (WebGL2)" even when the live view is drawn by WebGPU.

The path tracer already exists (`site/js/shaders/pathtrace.wgsl`, matched to the CPU `PhotoRenderer` at FLIP 0.0193 on the flagship room). What is missing is (a) a shared "photo when still" module any 3D demo can plug in, (b) a convergence measure so "done" means something, and (c) the per-demo scene and camera exports. This plan builds those and adopts them in four demos whose scenes already pack for the GPU tracer.

## Key Decisions

- **Decisions live in Rust, JS only replays.** A new `simbiguity_render::trace::photo_mode` module owns the stillness gate (how many unchanged frames before tracing starts, when to cancel) and the noise estimator. Each adopting bridge exposes one `*_photo_still(handle) -> i32` export (0 moving, 1 settling, 2 ready) updated inside the view's existing frame step, plus a handle-free `*_photo_noise_estimate`. The shared JS module never compares matrices itself; it reads the state code. This replaces the JS-side `isCameraAndSceneStill` pattern in `site/js/wgpu-restir-gi-uniforms.js` for photo purposes (ReSTIR's own amortisation is untouched).
- **"Still" means camera and scene.** The gate compares the 28-float trace camera (`pack_scene_camera_f32`) bit-for-bit and a `scene_revision: u64` each view bumps on any edit (preset, lamp slider, door, material). A demo whose scene animates while idle (for example the flagship with breeze on) simply never reaches "ready", and the HUD says "Photo: waiting for a still scene". We never pause a simulation behind the learner's back.
- **Convergence = doubling estimator, no reference needed.** For independent Monte Carlo samples, the RMS difference between the N-spp and 2N-spp images equals, in expectation, the noise standard deviation of the 2N image (I₂ₙ − Iₙ = (I′ₙ − Iₙ)/2, variance σ²/2N). We read back the linear HDR buffer (`WebGpuPhotoExecutor.readFloatImage()` already exists for `webgpu-photo-reference.js`) at 8, 16, 32, … spp, and Rust computes the mean relative luminance RMS over 4×4 blocks. "Done" = estimate ≤ 2 %, or 256 spp, whichever first; tracing then stops so an idle tab stops using the GPU.
- **WebGPU hardware only for the automatic mode.** If `supportsHardwareWebGpu` refuses (no `navigator.gpu`, software adapter), automatic photo is disabled and the HUD says "Photo: unavailable (no hardware WebGPU)". The CPU `PhotoRenderer` fallback stays reachable only through the flagship's existing manual button: at ~27k samples/s it cannot meet a "seconds" promise.
- **Resolution: CSS pixels, capped.** The photo traces at the canvas's CSS size capped at 1600×1000 (1440×900 on the reference Mac = 1.30 M px, not the 5.2 M px device-pixel canvas) and is drawn scaled. Device-pixel photos are a follow-up once real per-pass timings are known.
- **Speed guard:** while moving, the module costs one export call per frame and no GPU work. While tracing, passes per animation frame adapt so the trace slice stays ≤ 12 ms (`lastPassGpuMs` from `timestamp-query`, wall time otherwise), keeping input responsive, and the live renderer stops submitting frames, so the photo is not competing with the 157 ms/frame ReSTIR GI path in the flagship.
- **Realism guard:** the photo must not "pop" in brightness when it replaces the live frame: its mean luminance must be within 10 % of the live frame's at the same camera (both use the scene's exposure from `pack_scene_camera_f32`). A 150 ms crossfade hides residual differences. Converged photos are held to the existing FLIP ≤ 0.02 parity against CPU `PhotoRenderer`.
- **Scope: four demos.** flagship-room, indirect, materials and house already have `*_trace_scene_pack` exports. Outdoor demos (landscape, sea, rivers, forest) need `trace/outdoor.rs` scenes packed for the GPU and are named as the follow-up milestone, as is a denoiser (the WebGPU report estimates it cuts the samples needed from ~128 to 16–32 spp). This plan does not touch the queued GI, governor or TAA plans. Once it lands, `perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them` could use converged photos as per-demo references.
- **Measure first.** Real Apple-GPU ms/pass for `pathtrace.wgsl` has never been recorded: `docs/webgpu-report.md` has only analytical projections (M2 Pro ~125–230 ms per 1440p sample). Step 2 records it from the HUD on the reference Mac before the seconds targets are judged. All time targets are advisory.

## Implementation

### 1. Stillness gate and noise estimator in Rust
**New file**: `crates/simbiguity-render/src/trace/photo_mode.rs`
**File**: `crates/simbiguity-render/src/trace/mod.rs`

- `PhotoStillGate { last_camera: [u32; GPU_CAMERA_UNIFORM_FLOATS], last_revision: u64, still_frames: u32 }` with `observe(&mut self, camera: &[f32; GPU_CAMERA_UNIFORM_FLOATS], scene_revision: u64) -> PhotoPhase` (compares the raw f32 bit patterns, so it is deterministic). `PhotoPhase::{Moving, Settling, Ready}` maps to 0/1/2 for the ABI. `PHOTO_SETTLE_FRAMES = 12` (200 ms at 60 fps).
- `doubling_noise_estimate(half: &[f32], full: &[f32], width: u32, height: u32) -> Result<f64, PhotoModeError>`: mean over 4×4 blocks of |Y_full − Y_half| / max(Y_full, 1e-3), as an RMS. It has its own error enum (size mismatch, empty) and no `unwrap`. `PHOTO_NOISE_TARGET = 0.02` and `PHOTO_MAX_SPP = 256` are documented constants.
- Tests next to the code: a synthetic image with seeded (hand-written LCG) Gaussian noise of known σ; and a `PhotoRenderer` 64×40 run where the 2N-vs-N estimate is checked against the true error measured against a 1024-spp render of the same scene.

### 2. Shared photo-mode module and executor budget
**New file**: `site/js/photo-mode.js`
**File**: `site/js/webgpu-photo-session.js`

- `createAutoPhotoMode({ view, photoCanvas, liveCanvas, doc, hudId, raf })`: each frame it reads `view.photoStill()`. On `2` it creates a session via the existing `createPhotoRendererSession` (with `allowFallback: false`, and no CPU path in auto mode), steps it, and presents it to the overlay canvas with a 150 ms CSS opacity crossfade. On `0` it destroys the session and hides the overlay in the same frame. At power-of-two spp ≥ 8 it reads back linear HDR and calls `view.photoNoise(halfF32, fullF32, w, h)`, and it stops stepping at ≤ `PHOTO_NOISE_TARGET` or `PHOTO_MAX_SPP` (the constants are read from the bridge, not duplicated).
- Add an optional `cpuless` flag to the session (no `photoBegin` fallback) and expose `executor.readFloatImage()` through the session.
- A `formatPhotoHud(state)` pure function produces the readout strings ("Photo: refining, 48 spp, noise 3.1 %", "Photo: done …", "Photo: waiting for a still scene", "Photo: unavailable (no hardware WebGPU)").
- Passes per frame adapt: they double while the last slice was < 6 ms and halve while it was > 12 ms.
- Tests in `site/js/photo-mode.test.js` use a fake view, a fake session and a fake raf.

### 3. Flagship room adopts the shared module
**File**: `crates/simbiguity-render-wasm/src/flagship/photo.rs`
**File**: `crates/simbiguity-render-wasm/src/lib.rs`
**File**: `site/demos/flagship-room/photo.js`
**File**: `site/demos/flagship-room/index.html`

- Add `render_flagship_photo_still(handle) -> i32`, driven by a `PhotoStillGate` on the flagship view that is fed `pack_scene_camera_f32(&v.room.scene, v.camera.eye(), v.camera.view_projection(aspect))` and a `scene_revision` bumped by the preset, mode, dimmer, carry and breeze setters.
- Add a handle-free `render_photo_noise_estimate(half_ptr, full_ptr, width, height) -> f64` in `lib.rs`. JS writes the two buffers through the existing `render_mem_alloc`. The function is shared by the flagship, indirect and materials views (same wasm).
- The flagship routes these through `room-worker.js`, because the flagship's wasm lives in the worker.
- `photo.js` keeps the manual button (it forces a photo, CPU fallback allowed) but uses `createAutoPhotoMode` by default.
- In `index.html` the `<dt>` becomes "Photo", and the stale "Off (WebGL2)" default becomes "Live".
- Regenerate exports and headers with `cargo run -p xtask -- exports` and `cargo run -p xtask -- headers`.

### 4. Indirect foyer and materials bench adopt it
**File**: `crates/simbiguity-render-wasm/src/indirect_gi.rs`
**File**: `crates/simbiguity-render-wasm/src/materials.rs`
**File**: `site/js/indirect-bridge.js`
**File**: `site/js/materials-bridge.js`
**File**: `site/demos/indirect/demo.js`
**File**: `site/demos/materials/photo-controller.js`

- Indirect gets new exports `render_indirect_trace_camera` / `_ptr`, modelled on `render_materials_trace_camera`, and uses its `OrbitCamera`. It also gets `render_indirect_photo_still`, with the revision bumped by `render_indirect_set_lamp_x`.
- Materials gets `render_materials_photo_still`.
- The materials live/photo split keeps its divider (it is the teaching device), but its photo half now comes from the shared session on hardware WebGPU at full overlay size instead of the 240×150 CPU buffer (`PHOTO_W`/`PHOTO_H`). The CPU path remains when WebGPU is unavailable.

### 5. Walkable house adopts it
**File**: `crates/simbiguity-house-wasm/src/house_trace.rs`
**File**: `crates/simbiguity-house-wasm/src/lib.rs`
**File**: `site/js/house-bridge.js`
**File**: `site/demos/house/demo.js`

- Add `house_trace_camera(h, w, h)` / `_ptr`, using `self.player.eye()` / `view_projection`. Add `house_photo_still`, with the revision bumped on door toggles and furnishing changes. Add `house_photo_noise_estimate` (the same Rust function, exported from this wasm).
- The house's live view is WebGL2. Photo mode uses its own WebGPU device and a 2D overlay canvas, so it works on top of a WebGL2 demo unchanged. This proves the module is renderer-agnostic, which "every 3D demo" needs.

### 6. Real-GPU measurement and parity
**New file**: `site/integration/photo-mode.test.js`
**File**: `docs/webgpu-report.md`

- A headless Dawn/SwiftShader test (correctness only) at 64×40 for each of the four demos: the gate reaches ready after 12 still frames, the noise estimate decreases monotonically with spp, and the converged image matches the CPU `PhotoRenderer` within FLIP ≤ 0.02 (indirect, house). The flagship and materials are already covered by `webgpu-photo-parity`.
- Record the measured ms/pass and seconds-to-2 %-noise at 1440×900 on the reference Mac (Chrome, Metal) from the HUD into `docs/webgpu-report.md`, replacing the M2 Pro projection.

## Reused existing code

- `WebGpuPhotoExecutor`, `createPhotoRendererSession`, `supportsHardwareWebGpu`, `cameraMetaFromArray`, `presentRgbaToCanvas` (`site/js/webgpu-photo.js`, `site/js/webgpu-photo-session.js`, `site/js/webgpu-photo-layout.js`) are the whole GPU path tracer and its session lifecycle. This plan wraps them; it does not rewrite them.
- `site/js/shaders/pathtrace.wgsl` is unchanged: it already uses the WebGPU core maximum of 8 storage buffers, which is why the noise estimate uses CPU-side doubling snapshots rather than a new GPU variance buffer.
- `accumToLinearRgb` and the linear readback from `site/js/webgpu-photo-reference.js`.
- `LiveGpuScene`, `pack_scene_camera_f32`, `GPU_CAMERA_UNIFORM_FLOATS` (`crates/simbiguity-render/src/trace/`), and the existing `render_flagship_trace_scene_pack`, `render_indirect_trace_scene_pack`, `render_materials_trace_scene_pack`, `house_trace_scene_pack` exports.
- `render_materials_trace_camera` as the template for the new camera exports. `render_mem_alloc` for passing buffers into wasm.
- `createFlagshipPhotoController` / `formatPhotoTelemetry` in `site/demos/flagship-room/photo.js` (refactored onto the shared module).
- Completed plans: `add-webgpu-compute-photo-mode-for-gpu-path-traced-stills`, `investigate-a-webgpu-backend-gpu-path-tracing-and-better-live-light`, `reference-renderer-for-every-material-mesh-path-tracing-ggx-importance-sampling-and-a-photo-mode`, `realism-you-can-see-score-every-flagship-demo-at-full-resolution-against-a-high-sample-reference-including-detail-and`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| still_gate_ready_after_settle_frames | 12 | exact | required | `PhotoStillGate` returns Ready on exactly the 12th identical camera + revision |
| still_gate_drops_to_moving_on_change | 0 | exact | required | frames of delay between a 1-ulp camera change or revision bump and `Moving` |
| doubling_noise_estimate_matches_known_sigma | ≤ 0.10 | — | required | relative error of the estimate vs analytic σ/√(2N) on a seeded synthetic image |
| doubling_noise_tracks_photo_renderer_error | 1.0 | ± 0.25 | required | estimate ÷ true RMS error against a 1024-spp CPU `PhotoRenderer` render, 64×40 scene, N = 32 |
| photo_noise_estimate_is_deterministic | 0 | exact | required | bit difference between two estimates on the same buffers |
| photo_mode_cancels_on_motion_within_one_frame | ≤ 1 | — | required | animation frames from `photoStill()` = 0 to the overlay being hidden and the session destroyed |
| photo_mode_idle_cost_while_moving | ≤ 1.02 | — | target | live frame-time ratio with the module on vs off while the camera moves (one export call per frame) |
| photo_mode_trace_slice_ms | ≤ 12 | — | target | per-animation-frame trace slice once the adaptive pass count settles, reference Mac |
| photo_live_mean_luma_ratio | 1.0 | ± 0.10 | target | photo vs live frame mean luminance at the same camera, flagship Noon (no brightness pop) |
| photo_converged_flip_vs_cpu_indirect | ≤ 0.02 | — | required | Dawn parity at 64×40, 256 spp vs CPU `PhotoRenderer` |
| photo_converged_flip_vs_cpu_house | ≤ 0.02 | — | required | Dawn parity at 64×40, 256 spp vs CPU `PhotoRenderer` |
| flagship_photo_seconds_to_noise_002 | ≤ 5 | — | advisory | seconds from Ready to estimate ≤ 2 % at 1440×900 CSS px, reference Mac (Chrome, Metal) |
| house_photo_seconds_to_noise_002 | ≤ 8 | — | advisory | same measure, walkable house ground floor |
| photo_resume_live_ms | ≤ 16.7 | — | target | input to first live frame drawn after a photo was shown, reference Mac |

## Scenarios to Demonstrate

- **Flagship room, camera still at Noon:** 1 s after the last input the HUD reads "Photo: refining" with a rising spp count. A later capture shows "Photo: done, noise ≤ 2 %" and a visibly clean, noise-free image with soft contact shadows.
- **Flagship room, moving:** mid-drag the HUD reads "Photo: Live" and the live WebGPU frame is shown (no overlay).
- **Indirect foyer:** after moving the lamp slider and letting go, the photo restarts from 0 spp (the revision bumped).
- **Materials bench:** the split divider shows live raster on the left and the full-size WebGPU photo on the right.
- **Walkable house (WebGL2 live view):** standing still in the living room, the overlay refines to a path-traced photo, which shows that the module works over a WebGL2 demo.
- **No hardware WebGPU (forced fallback adapter):** the HUD reads "Photo: unavailable (no hardware WebGPU)" and the live view is unaffected.