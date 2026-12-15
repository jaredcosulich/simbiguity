---
title: "Photorealistic 3D sunlit pool with dispersive RGB spectral caustics"
mode: ui
createdAt: "2026-12-15T11:34:45Z"
source: manual
---

## Summary

`site/demos/caustics/` currently renders `simbiguity-optics::caustics` as a flat monochrome 2D Canvas bitmap. In real sunlit water, two visual phenomena create unmistakable photorealism: (1) **chromatic dispersion** — water's refractive index varies with wavelength ($n_R \approx 1.331$ at 656 nm, $n_G \approx 1.335$ at 546 nm, $n_B \approx 1.340$ at 450 nm), splitting intense caustic filaments into subtle red-gold and cyan-blue spectral fringes; and (2) **3D perspective through a Fresnel water surface** over a textured submerged basin with Beer-Lambert cyan-blue water absorption. This plan adds dispersive RGB caustic computation to `simbiguity-optics::caustics` and upgrades `site/demos/caustics/` to an orbitable 3D PBR sunlit swimming pool and pebble creek showcase via `simbiguity-render` and `WebGL2Executor`.

## Key Decisions

- **Dispersive RGB caustics in `simbiguity-optics/src/caustics.rs` with per-channel energy conservation.** Add `WATER_DISPERSION_RGB: [f64; 3] = [1.331, 1.335, 1.340]` (Cauchy dispersion of fresh water at 20 °C for red/green/blue primaries) and `caustic_irradiance_rgb(...) -> SpectralCausticMap` calling the existing energy-conserving Snell/Fresnel splatting kernel once per channel (with configurable dispersion exaggeration slider from `1×` physical to `3×` educational). Each channel independently conserves total transmitted power to machine precision, and with equal indices `[1.333, 1.333, 1.333]` it reproduces `CausticMap` identically.
- **3D PBR sunlit pool & pebble creek bed in `simbiguity-optics-wasm` + `simbiguity-render`.**
  - **Pool/creek basin**: 3D tiled ceramic pool (grout grid + stone coping) and a natural submerged pebble creek preset, shaded with `Look::realistic()` and Beer-Lambert underwater attenuation $\exp(-\sigma_{\text{RGB}} d)$ (stronger red absorption, leaving deeper water luminous turquoise).
  - **Live HDR caustic floor texture**: upload the dispersive RGB caustic map as an emissive/lightmap texture applied to the submerged floor and lower walls, driving subtle HDR bloom on bright focal filaments.
  - **Refractive/reflective water surface**: animated 3D heightfield mesh driven by `simbiguity-waves`, shaded with Fresnel sky reflection (`SkyIbl`) and view-angle transmission so looking steeply down reveals the dancing rainbow-edged caustics on the tiles while grazing angles mirror the sunlit sky.
- **Interactive ripple poking on the 3D water surface.** Clicking/dragging on the water surface via ray-picking injects circular ripples into `simbiguity-waves` and immediately focuses expanding concentric caustic rings on the 3D pool floor below.

## Implementation

### 1. Add dispersive RGB spectral caustics to `simbiguity-optics`

**File**: `crates/simbiguity-optics/src/caustics.rs`

Add `WATER_DISPERSION_RGB`, `SpectralCausticMap` (RGB irradiance planes + per-channel incident/transmitted power), and `caustic_irradiance_rgb` reusing the existing refracted-quad splatting kernel and unit-tested for per-channel power conservation and wavelength-dependent focal-depth shift ($f(\lambda) = n(\lambda) R / (n(\lambda) - 1)$).

**File**: `crates/simbiguity-optics/src/lib.rs`

Re-export `SpectralCausticMap`, `caustic_irradiance_rgb`, and `WATER_DISPERSION_RGB`; update `api/simbiguity-optics.txt` (`cargo run -p xtask -- public-api`) and add a capability file under `crates/simbiguity-optics/capabilities/`.

### 2. Wire `simbiguity-optics-wasm` to `simbiguity-render` for 3D pool & creek rendering

**File**: `crates/simbiguity-optics-wasm/Cargo.toml`

Add `simbiguity-render` (`default-features = false, features = ["std"]`).

**File**: `crates/simbiguity-optics-wasm/src/lib.rs`

Add 3D orbit/zoom, water-surface ray-pick ripple poking, sun-elevation/depth/dispersion controls, and `optics_caustics_render_frame` command-buffer exports alongside existing optics & caustics exports.

**New file**: `crates/simbiguity-optics-wasm/src/caustics_scene.rs`

Build the 3D `Scene`: tiled pool / pebble creek basin with live RGB caustic lightmap + Beer-Lambert depth tint, animated 3D Fresnel water surface mesh, sunlit stone coping, `SkyIbl`, and `HdrPipeline` bloom.

### 3. Upgrade `site/demos/caustics/` to `WebGL2Executor` 3D viewport

**File**: `site/demos/caustics/index.html`

Promote the main viewport to WebGL2 3D with controls for Basin preset (Sunlit Pool / Pebble Creek), Depth, Sun Elevation, Dispersion (`1×` physical / `3×` prism), and Ripple Poke / Orbit toggle.

**File**: `site/demos/caustics/demo.js`

Initialize `WebGL2Executor.create(gl)` and `bindOrbitZoom`, dispatch 3D frames, and forward water-surface clicks into WASM ripple impulses.

**File**: `site/js/engines/optics.js`

Update bridge exports (`cargo run -p xtask -- exports`) and update `site/pkg-budget/simbiguity_optics_wasm.txt` if needed.

## Reused existing code

- `CausticMap`, `WATER_REFRACTIVE_INDEX` from `crates/simbiguity-optics/src/caustics.rs`
- `Tank` / wave surface heightfield from `crates/simbiguity-waves/src/lib.rs`
- `Scene`, `Mesh`, `HdrPipeline`, `Look`, `SkyIbl`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- Existing-implementation survey: `crates/simbiguity-optics/src/caustics.rs` currently computes a single scalar `WATER_REFRACTIVE_INDEX = 1.333` irradiance channel, and `crates/simbiguity-optics-wasm/Cargo.toml` does not depend on `simbiguity-render`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `spectral_caustics_conserves_power_per_channel` | 1.0 | ±1e-6 | required | ratio of total floor power to transmitted power for R, G, and B channels |
| `blue_focuses_shallower_than_red_in_water` | 0.025 | ±0.005 | required | focal-depth separation `f(n_R) - f(n_B)` for a `R = 0.25 m` bump (`n_R=1.331`, `n_B=1.340`) |
| `spectral_caustics_128x128_step` | <= 3.0 | — | target | ms per RGB caustic update in release (`#[ignore = "realtime_budget"]`) |

## Scenarios to Demonstrate

- **Sunlit ceramic pool at noon**: crisp dancing caustic network with subtle red/blue spectral fringes projected across submerged blue tiles, viewed through a shimmering Fresnel surface.
- **Interactive ripple ring focus**: dropping a stone onto the 3D pool surface sends concentric rings across the water that focus bright moving caustic arcs across the pool floor and walls.
- **Shallow sunlit pebble creek at golden hour**: oblique sunlight stretching elongated prismatic caustic filaments across natural riverbed stones with turquoise Beer-Lambert depth absorption.