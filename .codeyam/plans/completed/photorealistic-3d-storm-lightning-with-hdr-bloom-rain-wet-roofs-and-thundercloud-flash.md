---
title: "Photorealistic 3D storm lightning with HDR bloom, rain-wet roofs and thundercloud flash"
mode: ui
createdAt: "2026-12-15T11:34:45Z"
source: manual
---

## Summary

`simbiguity-lightning` already includes a full 3D dielectric breakdown solver (`LaplaceGrid3d` and `box_counting_dimension_3d` in `crates/simbiguity-lightning/src/lib.rs`), yet `site/demos/lightning/` renders lightning exclusively as flat 2D Canvas strokes (`site/demos/lightning/render.js`). Meanwhile, `simbiguity-render` already has HDR dual-filter bloom (`bloom.rs`), rain-wet PBR materials (`rain.rs`), volumetric storm clouds (`clouds.rs`), soft shadows (`shadow_pass.rs`), and mesopic night adaptation (`vision.rs`). This plan upgrades `site/demos/lightning/` to a photorealistic 3D nocturnal thunderstorm landscape where 3D branching stepped leaders descend from illuminated thundercloud bases toward a rain-slicked village church spire and trees, flashing the whole valley with dynamic HDR light and bloom.

## Key Decisions

- **Use `simbiguity-lightning`'s existing 3D solver (`LaplaceGrid3d`) for the 3D storm scenes.** Build a 3D tapered tube/branch mesh directly from the grown 3D stepped-leader tree: main return-stroke channel rendered with high HDR blue-white plasma radiance (~20,000 K black-body / N₂/O₂ discharge tint) and thinner side branches decaying smoothly in radius and brightness, producing realistic corona haloes through `HdrPipeline` + dual-filter `bloom`.
- **Transient lightning illumination + wet PBR surfaces.** Place 3–4 dynamic point lights along the return stroke (cloud base, mid-channel, strike point) whose intensity follows a physically inspired fast-rise / exponential-decay flash envelope (`~100 ms` persistence + optional restrike flicker). Apply `simbiguity_render::rain::wet_material` to the village rooftops, cobblestones, church spire, and terrain so every flash produces crisp wet specular highlights and dramatic shadows across the scene.
- **Preserve the rolling-sphere protection, $\eta$ branching sweep, and Lichtenberg wood presets.** In 3D, the IEC 62305 rolling-sphere lightning-rod preset renders a subtle translucent protection sphere around the lightning rod so users can orbit and inspect the protected cone in 3D; the $\eta$ sweep lets users orbit 3D fractal discharge trees (`box_counting_dimension_3d`); and the Lichtenberg preset renders glowing carbonized wood-grain discharge paths across a textured timber slab.

## Implementation

### 1. Upgrade `simbiguity-lightning-wasm` to emit 3D `simbiguity-render` scenes

**File**: `crates/simbiguity-lightning-wasm/Cargo.toml`

Add `simbiguity-render` (`default-features = false, features = ["std"]`) and `simbiguity-colour`.

**File**: `crates/simbiguity-lightning-wasm/src/lib.rs`

Add 3D camera orbit/zoom, trigger-strike/flash-time controls, and `lightning_render_frame` command-buffer exports while keeping existing 2D/3D strike-statistics, rolling-sphere, thunder-delay, and determinism (`lightning_fingerprint`) exports intact.

**New file**: `crates/simbiguity-lightning-wasm/src/scene.rs`

Construct the 3D nocturnal storm `Scene`: wet-PBR terrain, procedural village cottages and tall church spire (plus optional lightning rod for the rolling-sphere preset), overhead storm `CloudLayer` + `Medium::fog` haze, procedural 3D branching bolt mesh built from `LaplaceGrid3d` stepped-leader segments, transient return-stroke point lights with soft shadows, HDR bloom, and night-sky exposure (`Look::realistic()`).

### 2. Upgrade `site/demos/lightning/` to `WebGL2Executor` 3D viewport

**File**: `site/demos/lightning/index.html`

Host the WebGL2 3D nocturnal storm canvas alongside the existing scene selector (Village Spire, Rolling-Sphere Rod, $\eta$ Fractal Sweep, Lichtenberg Wood), $\eta$ slider, trigger-strike button, and thunder-delay / fractal-dimension readouts.

**File**: `site/demos/lightning/demo.js`

Initialize `WebGL2Executor.create(gl)` and `bindOrbitZoom`, animate the stepped-leader growth, return-stroke flash decay, cloud illumination, and thunder propagation ring/audio cue.

**File**: `site/demos/lightning/render.js`

Retire the 2D bitmap canvas path in favour of the 3D WebGL2 viewport while retaining any pure formatting/overlay helpers needed by the HUD and updating `site/demos/lightning/render.test.js`.

**File**: `site/js/engines/lightning.js`

Update exported WASM symbols (`cargo run -p xtask -- exports`) and update `site/pkg-budget/simbiguity_lightning_wasm.txt` if needed.

## Reused existing code

- `LaplaceGrid3d`, `box_counting_dimension_3d`, `strike`, `thunder` from `crates/simbiguity-lightning/src/lib.rs`
- `Look` (`Look::realistic`) from `crates/simbiguity-render/src/look.rs`
- `Scene`, `Mesh`, `HdrPipeline`, `CloudLayer`, `Medium`, `Shadow`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `wet_material` from `crates/simbiguity-render/src/rain.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- Existing-implementation survey: `crates/simbiguity-lightning/src/lib.rs` already exports `LaplaceGrid3d` and `box_counting_dimension_3d`, while `crates/simbiguity-lightning-wasm/Cargo.toml` does not yet depend on `simbiguity-render`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lightning_3d_bolt_mesh_has_branches` | >= 20 | — | required | 3D DBM leader produces a multi-segment branching tube mesh |
| `lightning_flash_illuminates_storm_scene` | >= 2 | — | required | active return stroke injects dynamic point lights along the channel |
| `lightning_3d_fractal_dimension_in_range` | 1.75 | ±0.35 | target | 3D leader at `eta = 2` exhibits realistic dielectric breakdown fractal dimension |

## Scenarios to Demonstrate

- **Nocturnal strike on a rain-slicked village church spire**: glowing blue-white branching 3D bolt with HDR bloom lighting up storm-cloud undersides and casting sharp shadows off wet rooftops.
- **IEC 62305 rolling-sphere protection cone in 3D**: orbitable lightning rod beside a building with a translucent rolling-sphere envelope showing strikes captured by the mast.
- **3D $\eta$ branching sweep**: contrasting bushy low-$\eta$ (`η = 1`) discharges against crisp straight high-$\eta$ (`η = 4`) leaders from multiple orbit angles.