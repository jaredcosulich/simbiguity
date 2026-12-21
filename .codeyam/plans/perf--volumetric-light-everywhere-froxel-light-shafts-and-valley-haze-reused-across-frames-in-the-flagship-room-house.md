---
title: "perf -- Volumetric light everywhere: froxel light shafts and valley haze, reused across frames, in the flagship room, house, landscape and forest"
mode: ui
createdAt: "2026-12-21T21:10:02Z"
prefix: "perf"
order: 23
source: manual
---

## Summary

Light you can see in the air is one of the strongest cues that a picture is real. Today only a few demos have it (air, forest, the quake and paddock dust, the storm and valley fog in clouds/weather), and it costs a lot: every half-resolution pixel marches 48 depth slices and runs every light and shadow-map lookup at every slice. This plan makes volumetric light a cheap shared feature of the renderer and turns it on where it matters most:

- **Flagship Period Room:** dusty sunbeams fall through the east sash window at the Noon preset, with the shaft edges set by the real sun shadow.
- **House:** a faint dust haze inside the rooms, so daylight through the windows shows as soft shafts in the hallways and rooms.
- **Landscape:** low valley haze that lies in the hollows and thins with height, on top of the existing aerial perspective.
- **Forest:** keeps its sun shafts with no visible change, but they cost much less.

The light in the air is computed once per cell of a coarse 3D grid that follows the camera (a "froxel" grid), reused from frame to frame with temporal reprojection, and then looked up per pixel. The lighting work per frame drops from tens of millions of light evaluations to under one million, and the result is checked against the existing, tested CPU ray march.

## Key Decisions

- **One froxel grid, stored as a 2D atlas.** A fixed 160 × 90 × 64 grid (921,600 cells), exponential depth slices as in `Froxels::slice_depth`, stored as an 8 × 8 tiled RGBA16F atlas (1280 × 720). Each executor already supports any 2D `CreateTarget` size (`push_op4(15, …)` in `crates/simbiguity-render/src/pipeline.rs`), so neither the WebGL2 nor the WebGPU executor needs a new op. 3D textures and compute are a later option, not a prerequisite.
- **Three passes in place of one heavy march:**
  1. `AirInject` (one fragment per froxel) evaluates density, extinction and the lit source term (lights, shadows, ambient, Rayleigh/aerosol) at a temporally jittered depth inside each froxel, then blends with the reprojected history.
  2. `AirIntegrate` accumulates front to back along each froxel column, writing in-scatter and transmittance up to each slice.
  3. The existing `Program::Air` geometry branch replaces its 48-slice march with a two-slice lerp into the integrated atlas. Its sky-dome branch (`render_sky_dome`) and `AirApply` stay unchanged, so aerial perspective and the curved sky keep their current, parity-tested output.
- **Temporal reprojection that follows the cloud pattern.** A new `FroxelHistory` mirrors `CloudHistory` in `crates/simbiguity-render/src/cloud_temporal.rs`: ping-pong history atlases, a reprojection matrix from the previous view-projection, a Halton (`taa::halton`) depth jitter per frame, and history rejection on camera cuts, resizes and froxels that were off-screen in the previous frame. The blend weight is 0.9 history / 0.1 new. Jitter is derived only from the frame index, so replays are bit-identical.
- **Logic stays in Rust.** Grid sizing, atlas layout, jitter, reprojection matrices and rejection rules are computed in Rust and sent as uniforms. The shaders only evaluate them. A CPU reference (`froxel_volume`) runs the same three steps in `f64` and is the target for the shader-parity harness.
- **Turned on through the Look.** `LookFlags` gains `air` (on in `ALL`), so teaching demos and the flagship compare panel can switch it off. Scenes still supply their own `Medium` (the medium is data, not hard-coded). A `Look` with `air` off emits no air passes.
- **Speed guard for a realism feature:** the GPU cost of the air passes is measured A/B (air on vs off) from the WebGPU frame timestamp on the reference Mac. The target is ≤ 1.0 ms in the flagship room and ≤ 1.5 ms in the landscape, both `target` level. The deterministic count of source evaluations per frame is a native test.
- **Realism guard for a speed change:** the froxel result must match the existing per-pixel `media::march` and `march_atmosphere` within 3 %, the window shaft must keep its contrast, and the existing air-demo and forest parity sections must still pass.
- **Not in this plan:** heterogeneous density from the fluids/smoke engines (the `DensityVolume` boxes remain the interface), local light shafts from lamps in the house at night, froxel-lit transparent particles (motes keep their own path), and applying haze to every outdoor demo. That last one belongs to `perf--real-outdoor-ground-everywhere-every-terrain-demo-uses-landscape-s-layered-materials-sky-and-haze-driven-by-its`, which can adopt the landscape valley haze from this plan once it ships.

## Implementation

### 1. Froxel volume reference and temporal history

**File**: `crates/simbiguity-render/src/media.rs`

Add `Froxels::volume()` (fixed 160 × 90 × 64 grid, atlas tile layout and `atlas_uv(column, row, slice)`), and a CPU reference `froxel_volume(medium, atmosphere, lights, shadows, camera)` that runs inject → integrate → lookup in `f64` using the existing `light_source_term`, `ambient_source_term`, `transmittance` and `henyey_greenstein`. Tests compare it with `march` and `march_atmosphere` on the textbook cases already in this file (even fog, shadowed air, a bulb under the inverse-square law, density volumes) and count source evaluations per frame.

**New file**: `crates/simbiguity-render/src/media_temporal.rs`

`FroxelHistory` / `FroxelFrame`, modelled on `CloudHistory::begin`: previous view-projection, reprojection matrix, Halton slice jitter, ping-pong targets, and history validity (reset on resize, cut or teleport). Tests cover convergence for a static camera, rejection on a cut, and bit-identical replay.

### 2. Passes, programs and targets

**File**: `crates/simbiguity-render/src/pipeline.rs`

Add the `AIR_FROXEL_TARGETS` ping-pong pair and `AIR_INTEGRATED_TARGET` (atlas size, using the next free ids after `CLOUD_HISTORY_TARGET` = 42), plus `air_inject_pass` and `air_integrate_pass` next to `air_march_pass`. The march pass now also binds the integrated atlas.

**File**: `crates/simbiguity-render/src/commands.rs`

Add `Program::AirInject` and `Program::AirIntegrate` (next free program ids after `InstancedDepth` = 29), plus uniforms for the froxel grid, the reprojection matrix and the jitter.

**File**: `crates/simbiguity-render/src/frame.rs`

In the `air` block (`p.air_begin` … `p.air_apply_pass`), keep a `FroxelHistory` on `FrameBuf` the same way cloud history is kept, and emit inject → integrate → march → apply. Extend `air_passes_run_only_for_filmic_frames_with_a_medium` and `air_program_is_sent_the_lights` so the shadow and light uniforms reach `AirInject` (the pass that now reads them).

### 3. Shaders for both executors

**New file**: `site/js/shaders/air_inject.frag`, `site/js/shaders/air_integrate.frag`, `site/js/shaders/wgsl/air_inject.wgsl`, `site/js/shaders/wgsl/air_integrate.wgsl`

Move `density`, `source` and the shadow/cascade helpers out of `air.frag` and `air.wgsl` into the inject shaders without changing them. The integrate shaders are a plain front-to-back loop over ≤ 64 slices.

**File**: `site/js/shaders/air.frag`, `site/js/shaders/wgsl/air.wgsl`

Replace the geometry-pixel march loop with a lookup that lerps between two slices of the integrated atlas. The sky-dome branch is unchanged.

**File**: `site/js/webgl2-executor.js`, `site/js/wgpu-pipelines.js`, `site/js/wgpu-bindgroups.js`

Register the two programs, the inject one in the existing `"air"` bind-group family. This is table entries only, with no new logic in JS.

**File**: `xtask/src/shader_parity_p1_vol.rs`

Add parity sections for `air_inject` and `air_integrate` that check against the Rust reference in step 1.

### 4. Volumetric light in the Look

**File**: `crates/simbiguity-render/src/look.rs`

Add `LookFlags::air` with `with_air` / `without_air`. In `apply_core`, copy it into `Post` (`crates/simbiguity-render/src/pipeline.rs`). In `frame.rs`, AND the existing `air` condition with `post.air`.

### 5. First demos: flagship window shafts, house, landscape haze, forest

**File**: `crates/simbiguity-render-wasm/src/flagship_scene/lighting.rs`

In `apply_noon` (and the low-sun presets, more faintly), set `scene.medium = Medium::dust(…)` with one `DensityVolume` covering the room interior, so the shadowed sun through the east sash window makes a shaft. Add an "air" toggle to the flagship compare panel through `crates/simbiguity-render-wasm/src/flagship_controls.rs`.

**File**: `crates/simbiguity-house-wasm/src/house_scene.rs`

Add a faint interior dust `Medium` bounded to the house's portal level bounds, next to `Look::realistic().apply_to_scene_with_level`.

**File**: `crates/simbiguity-render-wasm/src/landscape_scene.rs`

Add valley haze: `Medium::fog` with a `DensityVolume` from the terrain's low ground up to about 40 m above it, denser at low sun, next to `scene.atmosphere = Some(lighting.atmosphere)`.

**File**: `crates/simbiguity-plants-wasm/src/forest_sync.rs`

No change to the medium. Its existing tests and the forest scenario capture show the faster path keeps the same picture.

### 6. Measure the cost on the reference Mac

**File**: `scripts/browser-bench/walk-runner.js`

Add an air on/off A/B to the flagship and landscape walks. Read the WebGPU frame timestamp (`site/js/wgpu-frame.js`) and record `air_gpu_ms_*` medians so the cost is visible next to the GI timings.

## Reused existing code

- `Medium`, `DensityVolume`, `Froxels`, `march`, `march_atmosphere`, `light_source_term`, `ambient_source_term`, `henyey_greenstein`, `Atmosphere` in `crates/simbiguity-render/src/media.rs` (from the completed plan `light-in-the-air-sunbeams-fog-and-dust-motes`)
- `CloudHistory::begin` and `CLOUD_HISTORY_TARGETS` in `crates/simbiguity-render/src/cloud_temporal.rs` (from `clouds-at-flight-simulator-quality-detailed-noise-multiple-scattering-silver-linings-and-temporal-reprojection`) as the reprojection and ping-pong model
- `halton` in `crates/simbiguity-render/src/taa.rs`
- `HdrPipeline::air_begin`, `air_march_pass`, `air_apply_pass` in `crates/simbiguity-render/src/pipeline.rs`
- The shadow and cascade helpers and `render_sky_dome` already in `site/js/shaders/air.frag` and `site/js/shaders/wgsl/air.wgsl`
- The shader-parity harness `xtask/src/shader_parity_p1_vol.rs` (it already covers `air.frag` and `air_apply.frag`)
- `Look` / `LookFlags` in `crates/simbiguity-render/src/look.rs`
- The forest fog in `crates/simbiguity-plants-wasm/src/forest_sync.rs` and the landscape atmosphere in `crates/simbiguity-render-wasm/src/landscape_scene.rs`
- Builds on the queued `perf--scorecard-judges-the-picture-black-frozen-blurry-and-speckled-frames-caught-by-the-real-gpu-walk-runner` (walk runner and picture metrics) and `perf--sharp-temporal-upscaling-in-motion-catmull-rom-history-velocity-weighted-feedback-and-jittered-reconstruction` (TAA smooths what remains of the froxel jitter). Neither is a hard prerequisite.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `froxel_volume_matches_reference_march_in_even_fog` | ≤ 0.03 | — | required | relative error of in-scatter and transmittance vs `media::march`, σ = 0.1 /m |
| `froxel_volume_matches_reference_march_atmosphere` | ≤ 0.03 | — | required | relative error per channel vs `march_atmosphere` at 8 km |
| `froxel_shadowed_air_scatters_no_light` | 0 | ±1e-9 | required | a froxel fully in shadow gets no in-scatter from that light |
| `froxel_source_evaluations_per_frame` | ≤ 1.0e6 | — | target | exact count of source evaluations; 921,600; the current march does (W/2)·(H/2)·48 = 21.2 M at a 1680 × 1050 render |
| `froxel_history_converges_for_a_still_camera` | ≤ 0.01 | — | required | relative residual after 32 frames; jittered inject plus 0.9 history blend settles to the converged volume |
| `froxel_history_is_rejected_on_a_camera_cut` | 0 | exact | required | history weight; no ghost shafts after a teleport or resize |
| `froxel_volume_replay_is_bit_identical` | 0 differing bits | exact | required | determinism: jitter from the frame index only |
| `look_without_air_emits_no_air_passes` | 0 | exact | required | `LookFlags::without_air` removes `AirInject`, `AirIntegrate`, `Air`, `AirApply` |
| `flagship_noon_window_shaft_contrast` | ≥ 4 | — | target | in-scatter in the sunlit beam vs the shadowed air beside it |
| `air_inject_shader_parity_max_error` | ≤ 1e-3 | — | required | max absolute error; GLSL and WGSL vs the Rust reference |
| `air_gpu_ms_flagship_noon` | ≤ 1.0 | — | target | median A/B on the reference Mac, WebGPU frame timestamp, air on minus air off |
| `air_gpu_ms_landscape_morning` | ≤ 1.5 | — | target | median A/B on the reference Mac; includes aerial perspective |
| `forest_frame_p95_ms` | ≤ 16.7 | — | advisory | p95 frame interval; forest already at 16.7 ms p95 (2026-12-21 survey); must not regress |

## Scenarios to Demonstrate

- Flagship Period Room at Noon: dusty sunbeams through the east sash window across the floor and dresser, with the shaft edges following the window frame's shadow
- The same view with air switched off in the compare panel, for comparison
- Walking through the flagship room: shafts stay put without shimmering or ghost trails, and a teleport shows no smear
- House at mid-morning: soft shafts in the hallway from the windows, faint haze in the rooms
- Landscape at dawn: low haze in the valleys that thins up the slopes, with the distant ridges still in aerial perspective
- Forest in the low-sun season: sun shafts between the trunks look the same as before, and the HUD shows the lower air cost