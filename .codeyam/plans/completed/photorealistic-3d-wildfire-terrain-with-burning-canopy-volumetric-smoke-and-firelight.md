---
title: "Photorealistic 3D wildfire terrain with burning canopy, volumetric smoke and firelight"
mode: ui
createdAt: "2026-12-15T11:34:44Z"
source: manual
---

## Summary

`site/demos/wildfire/` currently renders Rothermel fire spread as a flat top-down 2D pixel grid (`site/demos/wildfire/render.js`), while sibling landscape simulations like `lava`, `dunes`, `wind`, and `glaciers` render in full 3D PBR through `simbiguity-render` and `WebGL2Executor`. This plan upgrades the wildfire showcase to a photorealistic, orbitable 3D mountain landscape with instanced conifers that char from green to blackened snags as fuel burns, an HDR glowing fireline with black-body incandescence and dual-filter bloom, dynamic firelight casting shadows across ridges, wind-carried drifting embers, and a volumetric downwind smoke plume.

## Key Decisions

- **Keep `simbiguity-wildfire` pure and untouched in physics; upgrade the WASM bridge and browser view.** `simbiguity-wildfire` already computes elevation-aware Rothermel spread, elliptical expansion, Byram flame length, `CellBurnState` (unburned / burning / burned), and ember spotting. `simbiguity-wildfire-wasm` adds `simbiguity-render` (matching `crates/simbiguity-lava-wasm/Cargo.toml`) to emit `simbiguity-render` draw-command buffers for `WebGL2Executor`.
- **Photorealistic terrain, canopy, fireline, embers, and smoke using existing `simbiguity-render` primitives.**
  - **Terrain**: procedural 3D ridge/hillside mesh with normal-mapped grass, chaparral, and conifer-litter ground textures that darken into ash/charcoal as `CellBurnState::Burned` progresses.
  - **Instanced forest canopy**: instanced conifer trees placed over timber/chaparral cells that transition from lush foliage → orange-lit scorched crowns → blackened bare trunks as the flame front passes.
  - **HDR fireline & firelight**: black-body (`simbiguity_colour::blackbody`) emissive flame ribbons scaled by Byram flame length (`flame_length_m`), rendered through `HdrPipeline` + dual-filter bloom (`bloom.rs`) with dynamic point lights positioned along the active fire perimeter casting warm light and shadows across the valley.
  - **Embers & smoke**: wind-advected glowing ember particles (`Motes` / instanced quads) lofted during spotting regimes (`SPOTTING_WIND_THRESHOLD_M_S`) and a downwind volumetric smoke layer (`Medium::smoke` / `DensityVolume`) that attenuates sunlight and produces smoky atmospheric shafts.
- **Preserve all interactive controls, presets, paint tools, and readouts.** Users still paint mineral-earth firebreaks and ignite custom spots by clicking directly on the 3D terrain via `simbiguity_render::pick` raycasting, switch between Still-Air Circle, Wind-Driven Ellipse, Uphill Run, and Firebreak/Spotting presets, and inspect live Rothermel ROS, Byram intensity, and flame length readouts.

## Implementation

### 1. Upgrade `simbiguity-wildfire-wasm` to emit `simbiguity-render` 3D PBR frames

**File**: `crates/simbiguity-wildfire-wasm/Cargo.toml`

Add dependencies on `simbiguity-render` (`default-features = false, features = ["std"]`) and `simbiguity-colour` (mirroring `crates/simbiguity-lava-wasm/Cargo.toml`).

**File**: `crates/simbiguity-wildfire-wasm/src/lib.rs`

Extend the `wildfire_*` C-ABI with 3D camera orbit/zoom, ray-pick terrain coordinate lookup (for click-to-ignite and drag-to-paint firebreaks on the 3D mesh), and frame command-buffer encoding (`wildfire_render_frame`, command buffer pointer/length), while preserving determinism (`wildfire_fingerprint`) and physics readouts.

**New file**: `crates/simbiguity-wildfire-wasm/src/scene.rs`

Build and update the `simbiguity_render::Scene`: 3D hillside mesh with dynamic char/ember/ash PBR albedo+roughness+emissive texture updated from `Wildfire` grid state, instanced conifer canopy transforms/states, dynamic fireline point lights clustered along active `CellBurnState::Burning` cells, ember particles, and downwind `Medium::smoke` volumetric plume under `Look::realistic()` and `SkyIbl`.

### 2. Upgrade `site/demos/wildfire/` to `WebGL2Executor` 3D viewport

**File**: `site/demos/wildfire/index.html`

Update the canvas container and controls to host the WebGL2 3D viewport (orbit/zoom + click/drag terrain tools) alongside the existing physics readouts and preset switcher.

**File**: `site/demos/wildfire/demo.js`

Initialize `WebGL2Executor.create(gl)`, bind `bindOrbitZoom` (`site/js/orbit-input.js`) with a tool toggle between Orbit, Ignite, and Cut Firebreak (mapped through WASM terrain ray-picking), and drive the real-time animation loop.

**File**: `site/demos/wildfire/render.js`

Replace the Canvas2D pixel blitter with thin WebGL2 frame-dispatch helpers (or retire unused 2D pixel helpers cleanly while updating `site/demos/wildfire/render.test.js` to cover the new state/color/camera helpers).

**File**: `site/js/engines/wildfire.js`

Expose the new 3D frame/camera/pick exports (regenerated via `cargo run -p xtask -- exports`) and update `site/pkg-budget/simbiguity_wildfire_wasm.txt` if the PBR bridge requires a documented size-budget adjustment.

## Reused existing code

- `Wildfire` from `crates/simbiguity-wildfire/src/lib.rs`, and `CellBurnState`, `SPOTTING_FLAME_THRESHOLD_M`, `SPOTTING_WIND_THRESHOLD_M_S` from `crates/simbiguity-wildfire/src/mtt.rs`
- `Look` (`Look::realistic`) from `crates/simbiguity-render/src/look.rs`
- `Scene`, `Mesh`, `HdrPipeline`, `SkyIbl`, `Medium`, `DensityVolume`, `Motes`, `OrbitCamera`, `encode_frame`, `blackbody` from `crates/simbiguity-render/src/lib.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- 3D volcanic flank bridge pattern in `crates/simbiguity-lava-wasm/src/lib.rs`
- Existing-implementation survey: `crates/simbiguity-wildfire-wasm/Cargo.toml` currently does not depend on `simbiguity-render`, and `site/demos/wildfire/render.js` uses `getContext("2d")` `createImageData`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `wildfire_3d_command_buffer_non_empty` | >= 100 | — | required | encoded `u32` draw-command words for default 3D hillside frame |
| `wildfire_ray_pick_hits_hillside_center` | 0 | ±0.5 | required | ray from orbit camera through screen center hits terrain within 0.5 m |
| `wildfire_burning_cells_emit_hdr_firelight` | >= 1 | — | required | active fireline spawns dynamic warm point lights and emissive flux |

## Scenarios to Demonstrate

- **Wind-driven uphill run at golden hour**: glowing orange-yellow fireline racing up a forested 3D ridge, charring conifers behind the front and casting a sunlit downwind smoke plume.
- **Firebreak hold vs ember spotting breach**: cleared mineral-earth strip carved across the 3D hillside holding a low-wind fire, then glowing wind-borne embers lofting across the break under high wind to ignite a spot fire downwind.
- **Orbited close-up of the glowing fireline**: close perspective showing HDR bloom on the flames, lit tree crowns, and dark smoking ash bed behind the head fire.