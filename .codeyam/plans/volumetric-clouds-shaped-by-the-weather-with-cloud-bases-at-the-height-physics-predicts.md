---
title: "Volumetric clouds shaped by the weather, with cloud bases at the height physics predicts"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
---

## Summary

The weather engine already decides how much of the sky is cloud, when it rains and how damp the air is (`simbiguity-weather`), but the renderer can only dim the daylight by that number (`cloud_transmission`) — there are no clouds to look at. This plan adds **volumetric clouds**: real 3D cloud shapes ray-marched through the sky, shaped by the weather (cumulus on a warm humid afternoon, flat stratus on a grey day, towering cumulonimbus before a downpour), with cloud **bases at the height physics predicts** from temperature and dew point, lit by the sky engine's sun with the strong forward scattering of water droplets (the bright **silver lining**), multiple scattering so thick clouds stay white rather than going grey, and cloud **shadows** moving across the land. Clouds drift with the wind and evolve over the day.

## Key Decisions

- **Cloud base from the lifting condensation level**: `LCL ≈ 125 m × (T − T_d)` (Espy's approximation), from the weather's temperature and dew point — so a dry afternoon gives high bases and a humid morning low ones, which a learner can check against the sky.
- **Cloud type by stability and cover**: weather state picks a cloud-type profile (stratus, stratocumulus, cumulus, cumulonimbus) giving vertical density profiles, as in Schneider & Vos 2015 (*Horizon Zero Dawn* clouds). Shape from seeded 3D Worley–Perlin noise generated in Rust into a 3D texture.
- **Physically based lighting**: extinction from droplet number and size (σ ≈ 0.05–0.1 /m inside cumulus, cited), a two-lobe Henyey–Greenstein phase approximating Mie scattering, and Wrenninge's multiple-scattering octaves (2013) so the energy budget stays plausible. The reference path tracer's medium support can check the single-scattering part.
- **Cheap per frame**: quarter-resolution march with temporal reprojection through the existing TAA (`crates/simbiguity-render/src/taa.rs`), fixed step count; cloud shadows as a 2D transmittance map projected on the ground and fed into the sun's shadow term.
- **Logic in Rust**: the weather → cloud-layer mapping, the noise volumes and all parameters live in `simbiguity-render` (clouds as a medium) and the bridge; the shader only marches.

## Implementation

### 1. Cloud model

**New file**: `crates/simbiguity-render/src/clouds.rs`

`CloudLayer { base_m, top_m, cover, type, wind }`, `density_at`, noise-volume generation, `phase_two_lobe`, `multiple_scatter_octaves`, `lcl_height`. Weather-to-layer mapping lives in the bridge (`crates/simbiguity-render-wasm/src/weather.rs`) so render does not depend on the weather engine.

### 2. Shader and passes

**New file**: `site/js/shaders/clouds.frag`

Ray march between layer bounds, composite before the air/fog pass; cloud-shadow map pass. Encoded in `crates/simbiguity-render/src/frame.rs`.

### 3. Demo

**File**: `site/demos/weather/` (existing page)

Clouds shown with the day running; time-lapse speed control; camera can fly up through a cloud.

## Reused existing code

- `saturation_vapour_pressure`, `dew_point`, `cloud_transmission` from `crates/simbiguity-weather/src/derived.rs`
- `WeatherSim` from `crates/simbiguity-weather/src/evolve.rs`
- `sunlight` from `crates/simbiguity-sky/src/atmosphere.rs`
- `Medium`, `DensityVolume` and the froxel pass in `crates/simbiguity-render/src/media.rs`
- TAA in `crates/simbiguity-render/src/taa.rs`
- the existing weather scene in `crates/simbiguity-render-wasm/src/weather_scene.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lcl_from_temperature_and_dew_point` | 1250 m | ±1% | required | T = 25 °C, T_d = 15 °C |
| `cloud_transmittance_100m_cumulus` | 0.0067 | ±5% | required | σ = 0.05 /m: e^−5 |
| `two_lobe_phase_normalised` | 1.0 | ±1e-3 | required | ∫ p dω |
| `clear_sky_has_no_cloud_density` | 0 | 0 | required | cover 0 |
| `cloud_shadow_matches_cover_fraction` | 0 | ≤ 0.05 | target | shaded ground fraction − cover |
| `clouds_pass_cost_1080p` | ≤ 3 ms | — | advisory | GPU timer where available |

## Scenarios to Demonstrate

- A summer afternoon building cumulus, flat bases at the predicted height
- Overcast stratus day, flat grey light
- A thunderstorm tower before rain
- Sunset lighting clouds from below; silver lining with the sun behind a cloud
- Clear sky: no clouds, pass skipped