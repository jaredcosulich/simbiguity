---
title: "Photorealistic 3D volumetric cumulus clouds and atmospheric valley fog"
mode: ui
createdAt: "2026-12-15T11:34:44Z"
source: manual
---

## Summary

`simbiguity-render` already ships a physically-based volumetric cloud ray-marcher (`crates/simbiguity-render/src/clouds.rs`, `site/js/shaders/clouds.frag`, `cloud_shadow.frag`) with Henyey-Greenstein two-lobe scattering, multiple-scatter silver linings, and `lcl_height`, plus froxel volumetric fog (`crates/simbiguity-render/src/media.rs`). Yet `site/demos/clouds/` (`simbiguity-weather-wasm`) currently renders moist-air thermodynamics, dew/fog, and cumulus convection purely as flat 2D Canvas diagrams (`render-parcel.js`, `render-jar.js`, `render-night.js`). This plan upgrades `site/demos/clouds/` into an interactive 3D atmospheric landscape driven directly by `simbiguity-weather`'s thermodynamics, pairing live ray-marched volumetric cumulus towers, drifting cloud shadows, and valley radiation fog with a synchronized compact skew-T / parcel readout.

## Key Decisions

- **Couple `simbiguity-weather` moist thermodynamics directly to `simbiguity-render`'s `CloudLayer` and `Medium::fog`.**
  - Surface temperature $T_0$, relative humidity RH, and environmental lapse rate from `simbiguity-weather::moist` compute the exact lifting condensation level (LCL), level of free convection (LFC), equilibrium level (EL), CAPE, and dew point $T_d$.
  - Feed LCL directly as `CloudLayer`'s flat condensation base altitude (`base_m`), scale vertical cloud thickness and anvil/tower vigour from `EL - LCL` and CAPE, and drive cloud optical density from condensed liquid water content.
  - When nocturnal radiative cooling brings valley air to $T \le T_d$, populate `Medium::fog` (`DensityVolume` hugged to the valley floor) so realistic luminous ground fog pools in terrain hollows while mountain ridges poke above the inversion layer.
- **Keep the scientific instrumentation as a crisp side/inset panel.** Rather than throwing away the educational clarity of the rising parcel diagram (dry adiabat $\Gamma_d = 9.8\text{ K/km}$, moist adiabat $\Gamma_m$, LCL/EL markers, dew-point jar), render the photorealistic 3D sunlit landscape + ray-marched clouds in the primary WebGL2 viewport and keep a compact live temperature-altitude parcel profile synchronized with the same slider state.
- **Reuse existing cloud shaders without inventing a second cloud renderer.** Wire `simbiguity-weather-wasm` to `simbiguity-render` (`CloudLayer`, `CloudNoiseVolume`, `CloudType`, `Medium`, `Atmosphere`, `SkyIbl`, `HdrPipeline`) so `WebGL2Executor` runs the battle-tested `clouds.frag`, `cloud_shadow.frag`, `cloud_apply.frag`, and `air.frag` shaders.

## Implementation

### 1. Upgrade `simbiguity-weather-wasm` with a 3D `simbiguity-render` atmospheric scene

**File**: `crates/simbiguity-weather-wasm/Cargo.toml`

Add `simbiguity-render` (`default-features = false, features = ["std"]`), `simbiguity-sky`, and `simbiguity-terrain` (or build a lightweight rolling valley heightfield directly in-crate to stay lean under WASM budget).

**File**: `crates/simbiguity-weather-wasm/src/lib.rs`

Add 3D orbit/zoom camera exports and `weather_clouds_render_frame` command-buffer exports alongside existing moist-air parcel, dew-point, and fog query exports.

**New file**: `crates/simbiguity-weather-wasm/src/cloud_scene.rs`

Map `simbiguity-weather`'s parcel outputs (`lcl_m`, `el_m`, `cape_j_kg`, `dew_point_c`, `fog_liquid_water`) into `CloudLayer` (`base_m`, `thickness`, coverage, `CloudType::Cumulus` vs `Cumulonimbus` when CAPE is high), `Medium::fog` valley density volume, sun elevation/azimuth, and a sunlit rolling valley mesh receiving `cloud_shadow.frag` shadows under `Look::realistic()`.

### 2. Upgrade `site/demos/clouds/` to 3D volumetric WebGL2 + synchronized parcel inset

**File**: `site/demos/clouds/index.html`

Promote the primary canvas to a WebGL2 3D sky & valley viewport with a clean inset parcel/altitude profile canvas and the existing temperature, humidity, lapse-rate, and time-of-day sliders.

**File**: `site/demos/clouds/demo.js`

Initialize `WebGL2Executor.create(gl)` and `bindOrbitZoom`, animate drifting 3D cumulus towers and moving terrain cloud shadows in real time, and update the inset parcel chart on state change.

**File**: `site/js/engines/weather.js`

Expose the new 3D cloud-scene exports (`cargo run -p xtask -- exports`) and update `site/pkg-budget/simbiguity_weather_wasm.txt` if needed.

## Reused existing code

- `CloudLayer`, `CloudNoiseVolume`, `CloudType`, `lcl_height`, `phase_two_lobe`, `multiple_scatter_octaves` from `crates/simbiguity-render/src/clouds.rs`
- `Medium`, `DensityVolume`, `Atmosphere` from `crates/simbiguity-render/src/media.rs`
- `Look` (`Look::realistic`) from `crates/simbiguity-render/src/look.rs`
- `Scene`, `HdrPipeline`, `SkyIbl`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- Existing-implementation survey: `crates/simbiguity-render/src/clouds.rs` and `site/js/shaders/clouds.frag` already implement volumetric ray-marched clouds and cloud shadows, but `crates/simbiguity-weather-wasm/Cargo.toml` does not yet depend on `simbiguity-render`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cloud_layer_base_matches_computed_lcl` | 0 | ±1.0 | required | `CloudLayer` base altitude matches `simbiguity-weather` LCL within 1 m |
| `high_cape_increases_cloud_thickness` | >= 2.0 | — | required | unstable high-CAPE sounding produces at least 2× thicker cumulus towers than stable shallow cumulus |
| `valley_fog_activates_at_dew_point` | >= 0.005 | — | required | `Medium::fog` extinction becomes non-zero when surface `T <= T_dew` |

## Scenarios to Demonstrate

- **Afternoon fair-weather cumulus**: sunlit 3D green valley under puffy flat-bottomed cumulus clouds sitting at the exact LCL height, casting drifting shadows across hills.
- **Deep unstable convection (high CAPE / humid air)**: towering cumulus / cumulonimbus build-up with bright Henyey-Greenstein silver linings and dark self-shadowed bases.
- **Dawn radiation valley fog**: low golden sunrise skimming over a cool valley filled with volumetric ground fog (`T ≤ T_dew`) while hilltops rise into clear air.