---
title: "A camera that looks like footage: depth of field, motion blur, vignetting, grain and grading from aperture, shutter and ISO"
mode: ui
createdAt: "2026-12-08T17:42:52Z"
source: manual
dependsOn: ["realistic-by-default-one-look-every-3d-demo-uses-with-shadows-bounce-light-auto-exposure-and-dynamic-resolution"]
---

## Summary

The best games and flight simulators look real largely because they look like *footage*: things out of focus blur with a lens's bokeh, fast motion streaks for the length of the shutter, exposure follows the light, the edges of the frame darken slightly, and a dark scene shows a little sensor grain. simbiguity already models a physical camera — `crates/simbiguity-render/src/tonemap.rs` computes exposure from aperture `N`, shutter time `t` and ISO `S` — but those three numbers only set brightness. This plan makes them do everything they do on a real camera. The **aperture** sets depth of field (circle of confusion from the thin-lens equation, using the optics engine's formulas). The **shutter time** sets motion blur from per-pixel velocity. The **ISO** sets grain strength. The lens gets physically based **vignetting** (natural cos⁴ falloff) and optional subtle chromatic aberration. A **colour-grading LUT** stage completes it. So a learner can see why a wide aperture blurs the background and a slow shutter smears a spinning wheel.

## Key Decisions

- **Depth of field from the thin lens**: circle of confusion `c = A·|S₂ − S₁|/S₂ · f/(S₁ − f)` with the aperture diameter `A = f/N`, computed per pixel from depth, focus distance and focal length (from the camera's field of view and a sensor size, 36 mm full frame by default). It is rendered as a scatter-as-gather bokeh at half resolution with near and far layers (Jimenez 2014 style). Autofocus is optional: focus on the crosshair's depth.
- **Motion blur from velocity**: the TAA pass already needs a velocity buffer, and the blur length is velocity × shutter time / frame time, as in McGuire et al. 2012 (tile max velocity, neighbourhood gather). A 1/1000 s shutter freezes motion, and 1/30 s smears it.
- **Vignetting** is the natural `cos⁴θ` falloff of the image plane plus a mild optical term, scaled by aperture (vignetting fades when stopped down). **Grain** is luminance-dependent and seeded per frame index so captures are deterministic, scaled by ISO.
- **Grading** uses a 32³ 3D LUT texture generated in Rust (neutral by default, with "daylight film" and "overcast" presets), applied after tone mapping.
- **On in the realistic look, with tasteful defaults** (f/8, 1/60 s, ISO 100, and the LUT neutral). Teaching demos can exaggerate them.

## Implementation

### 1. Camera parameters

**File**: `crates/simbiguity-render/src/camera.rs`

`PhysicalCamera { focal_length_mm, sensor_mm, f_number, shutter_s, iso, focus_m }`, with the field of view derived from focal length and sensor, and `circle_of_confusion(depth)`.

### 2. DOF and motion blur passes

**New files**: `site/js/shaders/dof.frag`, `site/js/shaders/motion_blur.frag`

Pass encoding in `crates/simbiguity-render/src/pipeline.rs`. The velocity buffer is shared with `crates/simbiguity-render/src/taa.rs`.

### 3. Lens and sensor

**File**: `site/js/shaders/composite.frag`

Vignetting, grain and LUT application, with parameters and the LUT generated in `crates/simbiguity-render/src/tonemap.rs`.

### 4. Demo

**File**: `site/demos/camera/demo.js`

Aperture, shutter and ISO dials on a scene with a spinning fan and objects at several depths, showing the same exposure from different combinations of the three.

## Reused existing code

- `ev100` and the tone curve in `crates/simbiguity-render/src/tonemap.rs`
- `exposure` from `crates/simbiguity-render/src/brdf.rs`
- the thin-lens formulas in `crates/simbiguity-optics/src/lens.rs` (mirrored in render, which may not depend on an engine; a test cross-checks both)
- `TaaHistory` and the jitter in `crates/simbiguity-render/src/taa.rs`
- the existing camera demo bridge in `crates/simbiguity-render-wasm/src/camera.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `coc_50mm_f2_focus_2m_object_4m` | 0.321 mm | ±1% | required | A = 25 mm: 25·(2/4)·(50/1950) |
| `in_focus_plane_has_zero_coc` | 0 | 1e-12 | required | |
| `fov_from_50mm_full_frame` | 39.6° | ±0.1° | required | horizontal 36 mm: 2·atan(18/50) |
| `blur_length_scales_with_shutter` | 2.0 | ±1% | required | 1/30 s vs 1/60 s |
| `cos4_vignette_at_20_degrees` | 0.780 | ±0.002 | required | cos⁴ 20° |
| `grain_deterministic_per_frame` | 0 | 0 | required | identical frames for same index |
| `dof_and_blur_cost_1080p` | ≤ 2.5 ms | — | advisory | |

## Scenarios to Demonstrate

- Portrait-style shot: f/1.8 with the background softly blurred, and f/16 with everything sharp
- Spinning fan at 1/1000 s (frozen) and at 1/15 s (a disc)
- Low-light room at ISO 3200: visible grain
- Walking in the house with autofocus pulling to what you look at