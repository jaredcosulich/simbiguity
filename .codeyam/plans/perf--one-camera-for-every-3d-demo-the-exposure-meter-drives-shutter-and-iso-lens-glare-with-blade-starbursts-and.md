---
title: "perf -- One camera for every 3D demo: the exposure meter drives shutter and ISO, lens glare with blade starbursts and ghosts, lenses instead of bloom numbers"
mode: ui
createdAt: "2026-12-21T21:09:39Z"
prefix: "perf"
order: 20
source: manual
---

## Summary

Every 3D demo's camera becomes one consistent camera. Today the brightness of a frame comes from the eye-adaptation meter, while the motion blur and grain come from fixed lens dials (1/60 s, ISO 100) that never move. In a dark room the picture brightens by ten stops but shows no extra grain and no extra blur, which no real camera does. After this plan the meter works like a camera in aperture-priority mode. It keeps the aperture you chose and spends the light it needs on shutter time first, then on ISO. A dim room therefore shows a little grain and a slower shutter's longer smear, and a sunny street stays crisp and clean.

Bright lights also get the glare a real lens adds. A sun or bulb shows a diffraction starburst whose spike count comes from the number of aperture blades (6 blades give 6 spikes, 7 blades give 14), and the spikes get longer as you stop down. Faint ghost reflections of the source line up through the centre of the frame. Like the existing bloom, the glare is energy-conserving: it only moves light that the lens already scatters, so the picture gets no brighter overall.

Demos stop hand-tuning bloom numbers (0.085 to 0.28 today). Each one picks a lens: the realistic default, or a fast night lens for fireflies and lightning. The camera demo gains a Manual / Aperture-priority switch, a blade-count dial and a readout of the shutter time and ISO the meter chose.

## Key Decisions

- **Most of the camera already exists; do not rebuild it.** `PhysicalCamera` (crates/simbiguity-render/src/physical_camera.rs) already provides thin-lens depth of field, `blur_length` motion blur, ISO grain, cos⁴ plus optical vignetting, the 32³ grading LUT, AgX-style `tonemap` and threshold-free, energy-preserving `bloom` (bloom.rs). All of it shipped with the completed plans `a-camera-that-looks-like-footage-...` and `hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom`. The GLSL and WGSL ports already exist too (`dof.frag`/`dof.wgsl`, `motion_blur.frag`/`.wgsl`, `composite.frag`/`.wgsl`). This plan adds only what is missing:
  1. one exposure source of truth;
  2. lens glare;
  3. lens-derived scatter in place of per-demo magic numbers.
- **One exposure, three dials (the real gap).** `Look::step_exposure` writes `scene.ev100` from `AutoExposure`. Meanwhile `scene.post.camera.lens.shutter_s` and `.iso` stay at their defaults, so `grain_strength(iso)` and the motion-blur length ignore the exposure. Add `ExposureMode { Manual, AperturePriority }` to `PhysicalCamera`, with `PhysicalCamera::meter(ev100)`. It keeps `f_number`. It sets `t = N²·100 / (S·2^EV)` at ISO 100 until `t` exceeds the handheld limit `max(1/30 s, 1/focal_length_mm)`. It then holds `t` there and raises ISO up to `MAX_ISO = 25600`, and only after that lengthens `t`. Hand-computed:
  - EV₁₀₀ 12 at f/8 gives `t = 64/4096 = 1/64 s` at ISO 100.
  - EV₁₀₀ 4 at f/2.8 would need `t = 7.84/16 = 0.49 s`, so the meter holds `t = 1/30 s` and sets `ISO = 100·7.84·30/16 = 1470`.

  In aperture-priority mode the invariant is `|lens.ev100() − scene.ev100| ≤ 1e-9`. The meter is a pure function of the metered EV, so the result stays deterministic.
- **Glare is a redistribution inside the bloom budget, not added light.** `post.bloom` remains the total fraction of light the lens scatters. A lens-derived `glare_share` of that fraction feeds the starburst and ghost kernels, both normalised to unit sum, and the rest feeds the existing halo. Total light is unchanged to 1e-9 relative, which keeps the bloom module's threshold-free and energy-preserving promise.
- **Starburst physics (Fraunhofer diffraction from a polygonal aperture).** Straight blade edges diffract light perpendicular to themselves. With an even blade count opposite edges coincide, giving `N` spikes; with an odd count you get `2N`. Spike length scales with the Airy scale `2.44·λ·N` on the sensor (λ = 550 nm). At f/16 that is 21.47 µm, or 1.72 px at a 12.5 µm pitch (36 mm sensor across 2880 px, the reference Mac at DPR 2). Brightness falls off along each spike as `1/r²`, which is edge diffraction's far field. Rounded blades (`blade_roundness` 0..1) fade the spikes toward a plain Airy halo.
- **Ghosts:** for each of `GHOSTS = 4` reflections, the source at `uv` reappears at `0.5 + sᵢ·(0.5 − uv)`, with a per-ghost scale `sᵢ`, a tint from coating colour and a weight. Ghosts are read from bloom level D2 (quarter resolution). The starburst samples level D3 (eighth resolution) along the spike directions, with at most `GLARE_MAX_TAPS = 48` taps per pixel in total. That cap keeps the pass cheap at any resolution.
- **Lens presets replace magic bloom numbers.** `LensPreset::{Modern, NightFast}`:
  - `Modern`: 9 rounded blades, scatter 0.04, which equals today's `Post::filmic().bloom`. The default look therefore stays at bloom parity.
  - `NightFast`: f/1.4, 6 blades, older coating, scatter 0.14. This matches today's hand-set fireflies and lightning values, so those demos keep their look.

  Migrating hurricanes (0.24), orbits (0.28), aurora (0.085) and the optics caustics scene (0.14) is a named follow-up. Their scenes use the Display tone path, where glow, not lens physics, drives the halo.
- **Off means byte-identical.** With glare off (`blades == 0`, or camera effects off), the command buffer must equal today's byte for byte. Demos that have not opted in therefore cannot change or slow down.
- **Speed guard:** the glare pass runs at quarter resolution with bounded taps. Its advisory budget is ≤ 0.25 ms GPU at 2880×1800 on the reference Mac (Metal, WebGPU), measured with the per-pass timings in `site/js/gpu-timer.js`. **Realism guard:** energy conservation, spike-count and Airy tests are `required`. The camera demo's realism score must not fall below its floor from the queued `perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them` (referenced, not a dependency).
- **Follow-ups (out of scope):**
  - shutter-priority and full program modes;
  - spectral ghost dispersion;
  - an FFT-convolved, aperture-exact bloom kernel;
  - migrating the remaining four hand-tuned bloom demos.

## Implementation

### 1. Exposure modes and the meter

**File**: `crates/simbiguity-render/src/physical_camera.rs`

- Add `ExposureMode { Manual, AperturePriority }` and the fields `exposure_mode`, `blades: u8` and `blade_roundness: f64` to `PhysicalCamera`. The default is 9 blades with roundness 0.6, in `Manual` mode, so existing behaviour is unchanged.
- Add `PhysicalCamera::meter(&mut self, ev100: f64)`, `handheld_limit_s()` and `MAX_ISO`.
- Add `airy_diameter_um(lambda_nm)` and `spike_count()`.
- Add tests with `///` worked examples: 1/64 s at EV 12 f/8, ISO 1470 at EV 4 f/2.8, 6 blades giving 6 spikes, 7 blades giving 14 spikes, and 21.47 µm at f/16.

### 2. Look meters into the shared camera

**File**: `crates/simbiguity-render/src/look.rs`

`Look::step_exposure` writes `scene.ev100` as it does today. When `flags.camera_effects` is set and `scene.post.camera.lens.exposure_mode == AperturePriority`, it also calls `scene.post.camera.lens.meter(ev)`. Grain (`grain_strength`) and the motion-blur length then follow the exposure automatically through the existing `frame.rs` uniform packing, with no shader change. `CameraPost::realistic()` in `crates/simbiguity-render/src/pipeline.rs` switches to `AperturePriority`.

Tests:
- metered `lens.ev100()` equals `scene.ev100`;
- a dark room raises ISO and a bright one keeps ISO 100;
- the same histogram sequence gives bit-identical lens states.

### 3. Lens glare reference and presets

**New file**: `crates/simbiguity-render/src/lens_glare.rs`

The tested `f64` reference, operating on `bloom::Image` the same way `bloom.rs` does:
- `starburst(image, lens, pixel_pitch_mm)`, built from spike directions, `1/r²` falloff and a normalised kernel;
- `ghosts(image, lens)`, built from mirrored positions, scales and weights;
- `glare(image, strength, glare_share, lens)`, which redistributes light inside the bloom budget;
- `LensPreset::{Modern, NightFast}` with `scatter()` and `glare_share()`.

Register the module in `crates/simbiguity-render/src/lib.rs`. Add a `lens_glare` row next to `bloom` wherever the render crate's module docs list post effects.

### 4. Glare pass on the GPU (both back ends)

**File**: `crates/simbiguity-render/src/pipeline.rs`

- Add `GLARE_TARGET = 43`, `Program::Glare = 30` (in `crates/simbiguity-render/src/commands.rs`, with `is_fullscreen`) and `Uniform::CameraGlare = 122`. This last uniform carries the blade count, rotation, spike length in pixels and `glare_share`.
- `bloom_chain` gains a glare step after U1. At quarter resolution it reads D2 (ghosts) and D3 (starburst) and writes `GLARE_TARGET`. `finish_camera_inner` binds `GLARE_TARGET` in place of `up_target(1)` only when glare is active. Otherwise the commands are byte-identical to today.
- `crates/simbiguity-render/src/frame.rs` packs the uniform from `cam.lens`, next to the existing `camera_lens` and `camera_grade` packing.

**New files**: `site/js/shaders/glare.frag` and `site/js/shaders/wgsl/glare.wgsl`. Each mirrors `lens_glare.rs` line for line. JS changes are limited to registering the program in `site/js/wgpu-pipelines.js` and in the WebGL2 program table; there is no logic in JS.

### 5. Demos pick a lens instead of a bloom number

**Files**: `crates/simbiguity-fireflies-wasm/src/scene_build.rs`, `crates/simbiguity-lightning-wasm/src/scene.rs`

Replace `scene.post.bloom = 0.14` (and fireflies' `spread = 0.78`) with `LensPreset::NightFast.apply(&mut scene.post)`. A parity test asserts that the resulting `post.bloom` equals 0.14 exactly, so both demos keep their halo and gain the starburst on flashes.

### 6. Camera demo: the camera explains itself

**Files**: `crates/simbiguity-render-wasm/src/camera.rs`, `site/demos/camera/controls.js`

- Add the bridge exports `render_camera_set_mode(h, mode: u32)` and `render_camera_set_blades(h, blades: u32)`, plus `render_camera_metered(h, out_ptr)`, which writes the metered shutter seconds and ISO as two `f64` values. All use C-mappable types only. Regenerate the headers with `cargo run -p xtask -- headers` and `-- exports`.
- `controls.js` adds the Manual / Aperture-priority toggle, a blade dial (0 = off, 5–9) and a "1/30 s · ISO 1470" readout, with tests in `controls.test.js`.
- `crates/simbiguity-render-wasm/src/camera_scene.rs` sets the window sun bright enough to flare.

## Reused existing code

- `PhysicalCamera`, `coc_scale_mm`, `blur_length` and `autofocus_step` in `crates/simbiguity-render/src/physical_camera.rs`; the new fields extend this struct rather than adding a second camera type.
- `ev100`, `grain_strength`, `optical_vignette_k`, `tonemap` (AgX inset/outset) and the grading LUT in `crates/simbiguity-render/src/tonemap.rs`, all unchanged.
- `bloom::Image`, `downsample`, `tent` and the D1–D5/U1–U4 chain in `crates/simbiguity-render/src/bloom.rs` and `pipeline.rs::bloom_chain`. Glare reads levels that are already computed, so no extra downsampling is needed.
- `AutoExposure::step_histogram` and `LuminanceHistogram::from_scene` in `crates/simbiguity-render/src/eye.rs` as the meter's input.
- `CameraPost::realistic()`, `Look::teaching` and `LookFlags::camera_effects` in `crates/simbiguity-render/src/look.rs`, the existing shared look every 3D demo goes through.
- The velocity buffer (`crates/simbiguity-render/src/frame/velocity.rs`) and `motion_blur.frag`/`.wgsl`: the shutter length now comes from the meter, and the shaders do not change.
- The camera demo bridge `render_camera_set_lens` in `crates/simbiguity-render-wasm/src/camera.rs`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `aperture_priority_ev12_f8_gives_1_64s` | 0.015625 s | ±1e-12 | required | t = 8²·100/(100·2¹²) = 64/4096 |
| `aperture_priority_dark_room_raises_iso` | 1470 | ±0.5 | required | EV 4, f/2.8, t held at 1/30 s: 100·7.84·30/16 |
| `metered_lens_ev_matches_scene_ev` | 0 | ≤ 1e-9 | required | \|lens.ev100() − scene.ev100\| after `Look::step_exposure` |
| `metering_is_deterministic` | 0 | 0 | required | Same histogram sequence gives bit-identical `PhysicalCamera` |
| `six_blades_give_six_spikes` | 6 | 0 | required | Even blade count: opposite edges coincide |
| `seven_blades_give_fourteen_spikes` | 14 | 0 | required | Odd blade count: 2N |
| `airy_diameter_f16_550nm` | 21.47 µm | ±0.01 | required | 2.44·0.55·16 |
| `ghost_of_corner_source_mirrors_through_centre` | 0.2 | ±1e-12 | required | Source u = 0.8, s = 1 gives u′ = 0.2 (v 0.3 gives 0.7) |
| `glare_preserves_total_light` | 0 | ≤ 1e-9 relative | required | Σ(output) − Σ(input) over the bulb image |
| `modern_lens_scatter_matches_filmic_bloom` | 0.04 | 0 | required | Default look stays at bloom parity |
| `night_fast_lens_matches_fireflies_bloom` | 0.14 | 0 | required | Fireflies and lightning keep their halo |
| `glare_off_emits_identical_commands` | 0 | 0 | required | Byte-identical command buffer when blades = 0 or camera off |
| `glare_pass_taps_bounded` | ≤ 48 | — | required | Taps per pixel, a structural speed guard |
| `glare_pass_gpu_ms_1440x900_dpr2` | ≤ 0.25 ms | — | advisory | Reference Mac, WebGPU, `gpu-timer.js` per-pass timing |
| `camera_demo_frame_p95_ms` | ≤ 16.7 ms | — | target | Survey today: p95 16.8 ms at 59.9 fps, must not regress |

## Scenarios to Demonstrate

- Camera demo in aperture-priority mode with the bulb only. The readout shows a slow shutter and a high ISO, and grain is visible. With the sunbeam switched on, the readout drops to a fast shutter at ISO 100 and the grain disappears.
- Camera demo with the sun in the window at f/16 with 6 blades (six crisp spikes), compared with f/2 with 9 rounded blades (a soft round glow), plus ghosts lined up through the frame centre.
- The camera demo's spinning fan in Manual mode at 1/60 s, compared with aperture priority in the dark room, where the meter picks 1/30 s and the fan smears more.
- Fireflies meadow: flashes now carry a faint six-point starburst with the same halo as before.
- Lightning: the bolt flash flares with ghosts across the frame for one frame, then clears.
- Flagship room (WebGPU) with glare at default `Modern` settings: the window flare is subtle, and the frame time is unchanged within the advisory budget.