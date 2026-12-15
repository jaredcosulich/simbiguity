---
title: "Photorealistic 3D rivers, floods and whitewater hydraulic jumps"
mode: ui
createdAt: "2026-12-15T11:34:44Z"
source: manual
---

## Summary

`site/demos/rivers/` currently displays shallow-water flow (`simbiguity-rivers`) as a top-down 2D Canvas heatmap (`site/demos/rivers/render.js`). Because `simbiguity-rivers` already solves full 2D well-balanced Audusse-HLL shallow-water flow with bed elevation, water depth `h`, velocity `(u, v)`, and Froude number `Fr`, upgrading the bridge and demo to `simbiguity-render` + `WebGL2Executor` transforms it into a photorealistic 3D canyon and floodplain with Fresnel reflective water, depth-dependent turquoise-to-silt absorption, wet-darkened riverbanks, and aerated whitewater foam at dam-break bores and standing hydraulic jumps.

## Key Decisions

- **Build a dual-mesh 3D valley + dynamic water surface in `simbiguity-rivers-wasm`.**
  - **Terrain mesh**: 3D heightfield built from the `RiverField` bed elevation `z(x, y)` with procedural rock/gravel/grass PBR textures. Cells that are wet or recently submerged darken and drop roughness via `simbiguity_render::rain::wet_material` so floodplains visibly glisten as water recedes.
  - **Dynamic water mesh**: 3D displaced surface at `y = z + h` (masked smoothly where `h <= H_DRY`), with normals computed from `∇(z + h)` plus flow-advected micro-ripple detail normals driven by local `(u, v)`.
  - **Optical realism**: Fresnel sky/terrain reflections (`SkyIbl` + `ScreenGi` SSR), Beer-Lambert depth tinting (clear shallow pebble-visible water over shoals transitioning to deep teal/glacial-blue in pools), and procedural whitewater foam opacity driven by local Froude number (`froude_number`), hydraulic-jump depth gradient, and surface shear (`Fr ≥ 1` supercritical chutes and jump rollers foam brightly).
- **Keep interactive sculpting and presets intact.** Clicking/dragging on the 3D terrain via ray-picking lets users raise a weir/dam, breach a dam wall, or inject a rainstorm/flood pulse directly in 3D, alongside the existing Valley Narrows, Dam Break, Hydraulic Jump over a Weir, and Basin Fill presets plus cross-section/Froude readouts.

## Implementation

### 1. Wire `simbiguity-rivers-wasm` to `simbiguity-render`

**File**: `crates/simbiguity-rivers-wasm/Cargo.toml`

Add `simbiguity-render` (`default-features = false, features = ["std"]`) and `simbiguity-sky` (for physical sun/sky IBL matching the valley lighting).

**File**: `crates/simbiguity-rivers-wasm/src/lib.rs`

Add orbit/zoom camera controls, terrain ray-picking, and `rivers_render_frame` command-buffer exports while preserving existing physics query exports and determinism (`rivers_fingerprint`).

**New file**: `crates/simbiguity-rivers-wasm/src/scene.rs`

Assemble the 3D `Scene`: bed terrain mesh with wet-bank roughness/albedo map updated from max-submerged history, dynamic water-surface mesh from `z + h` with flow-advected normal perturbation, Beer-Lambert depth colour, Froude-driven whitewater foam albedo/roughness, directional sun with cascaded shadows (`Shadow`), `SkyIbl`, and `HdrPipeline` under `Look::realistic()`.

### 2. Upgrade `site/demos/rivers/` to `WebGL2Executor`

**File**: `site/demos/rivers/index.html`

Configure the primary WebGL2 3D viewport alongside the existing preset tabs, flow/weir/dam controls, Froude readout badge, and optional compact longitudinal water-surface profile plot.

**File**: `site/demos/rivers/demo.js`

Boot `WebGL2Executor.create(gl)` and `bindOrbitZoom`, dispatch 3D frames from `simbiguity-rivers-wasm`, and support click-to-breach/sculpt on the 3D canyon.

**File**: `site/demos/rivers/render.js`

Replace the 2D `putImageData` terrain/water rasterizer with lightweight HUD/profile helpers and update `site/demos/rivers/render.test.js` to match.

**File**: `site/js/engines/rivers.js`

Update bridge wrapper exports (`cargo run -p xtask -- exports`) and update `site/pkg-budget/simbiguity_rivers_wasm.txt` if needed.

## Reused existing code

- `RiverField`, `froude_number`, `recover_velocity`, `H_DRY` from `crates/simbiguity-rivers/src/lib.rs`
- `Look` (`Look::realistic`) from `crates/simbiguity-render/src/look.rs`
- `Scene`, `Mesh`, `HdrPipeline`, `SkyIbl`, `ScreenGi`, `Shadow`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `wet_material` from `crates/simbiguity-render/src/rain.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- Existing-implementation survey: `crates/simbiguity-rivers-wasm/Cargo.toml` does not depend on `simbiguity-render`, and `site/demos/rivers/render.js` currently uses 2D Canvas shading.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `rivers_3d_frame_emits_water_and_bed_draws` | >= 2 | — | required | both terrain bed and water surface draw calls encoded |
| `rivers_hydraulic_jump_foam_exceeds_subcritical` | >= 0.4 | — | required | foam factor at `Fr > 1` hydraulic jump exceeds calm subcritical pool |
| `rivers_wet_bank_reduces_roughness` | <= 0.35 | — | target | wetted riverbank roughness drops relative to dry soil (`>= 0.75`) |

## Scenarios to Demonstrate

- **Dam break surge down a dry 3D canyon**: churning whitewater bore racing between sunlit rocky canyon walls with wet-darkened banks trailing behind.
- **Standing hydraulic jump below a weir**: glossy accelerated supercritical sheet plunging into a foaming turbulent roller with deep reflective subcritical tailwater downstream.
- **Valley narrows acceleration & floodplain fill**: water squeezing through a gorge with visible depth-dependent turquoise-to-deep-blue absorption and sky reflections.