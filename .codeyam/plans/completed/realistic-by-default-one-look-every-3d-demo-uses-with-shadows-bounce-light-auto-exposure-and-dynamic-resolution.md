---
title: "Realistic by default: one look every 3D demo uses, with shadows, bounce light, auto-exposure and dynamic resolution"
mode: ui
createdAt: "2026-12-08T17:42:52Z"
source: manual
---

## Summary

simbiguity's renderer already has most of what makes a picture look real — shadows for sun, spot and point lights, live bounce light from irradiance probes, ambient occlusion and screen-space reflections, temporal anti-aliasing, filmic tone mapping, bloom, procedural textures — but **each feature is switched on only in its own showcase demo**. Everywhere else the floor is far lower. The walk demo (`crates/simbiguity-walk-wasm/src/view.rs`) draws with the old Blinn–Phong `Material::lit`, so its walls come out black and its crates as flat brown blocks with no shadows. The house (`crates/simbiguity-house-wasm/src/house_scene.rs`) uses flat untextured `Material::pbr` colours with no shadows and no bounce light. Only `indirect_scene.rs` uses probes and screen-space GI, and only the shadows/sun/air/night scenes cast shadows. This plan raises the floor in one move. A single **realistic look** becomes the default frame setup in `simbiguity-render`, and every 3D demo is migrated to it: every light casts a shadow, probes are placed automatically from the scene bounds, AO, reflections, TAA, bloom and filmic tone mapping are on, and auto-exposure follows the scene. A demo that teaches one effect turns that effect *off* to show the difference, instead of being the only place it is ever *on*. A **dynamic-resolution governor** keeps all of it within the frame budget, so realism never costs smoothness.

## Key Decisions

- **One preset, opt-out**: `Look::realistic()` (in new `crates/simbiguity-render/src/look.rs`) bundles shadow, GI, screen-GI, TAA, post and exposure settings; `Look::teaching(flags)` lets a demo switch individual effects off for a before/after comparison. Demos stop hand-assembling pipelines.
- **Shadows for every light within a budget**: a shadow atlas with a per-frame allocation by each light's screen contribution (largest first). Lights that miss out fall back to the probes' baked visibility rather than casting no shadow.
- **Automatic probe placement** from the scene's room bounds (portals already define the rooms). Only the indirect-light demo places probes by hand today.
- **Auto-exposure** generalises the existing eye-adaptation model (`crates/simbiguity-render/src/eye.rs`) from night vision to every scene: a log-luminance histogram (built in a reduction pass whose logic is encoded in Rust) drives the camera EV with the textbook adaptation time constants, so a lamp-lit room and a sunlit garden are both exposed correctly.
- **`Shading::Lit` is kept only for 2D/diagram views**: 3D scenes must use PBR. An xtask check enforces this so the floor cannot sink again.
- **Dynamic resolution**: render scale is adjusted from measured GPU frame time (EXT_disjoint_timer_query where available, else frame pacing), with TAA upsampling to the display. Steps are deterministic given the timings, and the scale is reported in the panel.

## Implementation

### 1. The realistic look

**New file**: `crates/simbiguity-render/src/look.rs`

Add the new `Look` type with its realistic and teaching presets, and its `apply(&mut Scene, &mut HdrPipeline)`. Uses `ScreenGi::on` from `crates/simbiguity-render/src/screen_gi.rs`, `Post::filmic` from `crates/simbiguity-render/src/pipeline.rs`, shadow setup from `crates/simbiguity-render/src/shadow.rs` and probes from `crates/simbiguity-render/src/probes.rs`.

### 2. Shadow budget and auto probes

**Files**: `crates/simbiguity-render/src/shadow_pass.rs`, `crates/simbiguity-render/src/frame/gi.rs`

A shadow-atlas allocator ranked by light contribution; `Probes::auto_for(scene)` places probe grids from the room bounds.

### 3. Auto-exposure and dynamic resolution

**Files**: `crates/simbiguity-render/src/eye.rs`, `crates/simbiguity-render/src/taa.rs`

A histogram-reduction pass and exposure step; a render-scale governor whose JS side (`site/js/frame-pacer.js`) only reports timings.

### 4. Migrate every 3D demo

**Files**: `crates/simbiguity-walk-wasm/src/view.rs`, `crates/simbiguity-house-wasm/src/house_scene.rs`, `crates/simbiguity-physics-view/src/lib.rs`, `crates/simbiguity-circuits-view/src/look.rs`, `crates/simbiguity-render-wasm/src/materials_scene.rs`, `crates/simbiguity-render-wasm/src/gallery_scene.rs`

Switch each to the new realistic look. Single-effect demos (shadows, indirect, air) keep their effect toggles, now as opt-outs. Recapture all scenario screenshots.

### 5. Floor check

**New file**: `xtask/src/realism_floor_tests.rs`

Fails if a 3D bridge builds a scene without a `Look`, or uses `Material::lit` / `Shading::Lit` for 3D geometry.

## Reused existing code

- `ScreenGi::on`, `env_brdf` from `crates/simbiguity-render/src/screen_gi.rs`
- `Post::filmic`, `HdrPipeline` from `crates/simbiguity-render/src/pipeline.rs`
- `Eye`, `Eye::step`, `Eye::ev100` from `crates/simbiguity-render/src/eye.rs`
- `jitter`, `TaaHistory` from `crates/simbiguity-render/src/taa.rs`
- `Shadow`, `ShadowMap` from `crates/simbiguity-render/src/shadow.rs`
- the frame pacer in `site/js/frame-pacer.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_3d_demo_uses_a_look` | 0 | 0 | required | violations found by the xtask scan |
| `no_lit_shading_in_3d_scenes` | 0 | 0 | required | violations |
| `auto_exposure_converges_to_middle_grey` | 0.18 | ±10% | required | uniform scene, mean exposed luminance after adaptation |
| `light_adaptation_time_constant` | 0.4 s | ±5% | target | from the existing eye model's cited constant |
| `shadow_budget_never_exceeded` | 0 | 0 | required | atlas over-allocation, 32 lights |
| `realistic_house_frame_time` | ≤ 16.7 ms | — | advisory | with dynamic resolution, mid-range laptop GPU |

## Scenarios to Demonstrate

- Walk demo before/after: black walls and flat crates vs lit, shadowed, bounce-lit room
- House: shadows under tables, light bleeding through doorways, corners darkened by AO
- Teaching toggle: indirect-light demo with probes switched off as an opt-out
- Walking from a dark room into a bright one: exposure adapts over a fraction of a second
- Heavy scene: render scale drops to hold 60 fps and the panel shows it