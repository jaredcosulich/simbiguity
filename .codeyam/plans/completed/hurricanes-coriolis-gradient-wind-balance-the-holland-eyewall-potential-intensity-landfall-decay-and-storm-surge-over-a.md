---
title: "Hurricanes: Coriolis, gradient-wind balance, the Holland eyewall, potential intensity, landfall decay and storm surge over a 3D ocean"
mode: ui
createdAt: "2026-12-15T13:54:31Z"
source: manual
dependsOn: ["perf--one-command-creates-a-complete-new-engine-cargo-xtask-new-engine-with-every-registry-entry-sorted-lists-and-a"]
---

## Summary

Simbiguity has weather for an afternoon (`crates/simbiguity-weather`: moist parcels, lifting, soundings, LCL), wind across a landscape (`crates/simbiguity-wind`), volumetric clouds in the renderer (`crates/simbiguity-render/src/clouds.rs`) and an ocean surface (`crates/simbiguity-render/src/ocean.rs`). Nothing works at the scale where the Earth's rotation matters. This plan adds a new engine, **`simbiguity-hurricanes`**, for tropical cyclones as a sequence of textbook ideas:

- the **Coriolis parameter** and why storms spin;
- **gradient-wind balance** between the pressure gradient, Coriolis and centrifugal forces;
- the **Holland (1980)** parametric pressure and wind profile, with a calm **eye** and the strongest winds in the **eyewall** at the radius of maximum wind;
- the **warm core**, which hydrostatically lowers the surface pressure;
- **Emanuel's potential intensity**, the speed limit set by sea-surface temperature and outflow temperature;
- the **pressure–wind relation** (Atkinson & Holliday 1977);
- translation asymmetry and boundary-layer inflow;
- **landfall decay** (Kaplan & DeMaria 1995);
- a first-order **storm-surge** estimate: inverse barometer plus wind setup over a shelf.

A 3D demo (`site/demos/hurricanes/`) shows the storm from orbit as a spiral of volumetric rainbands around a clear eye over a sunlit ocean. It then drops the camera into the eye's "stadium", and drives the storm ashore so the user can watch it weaken and the surge readout climb.

## Key Decisions

- **New Layer-3 engine `crates/simbiguity-hurricanes`** (`#![no_std]` + `alloc`, opt-in `std`, depending only on `simbiguity-math` + `simbiguity-core`; Cargo layout copied from `crates/simbiguity-glaciers/Cargo.toml`). The model is a **parametric vortex on a 2D storm-centred and world grid**, not a cloud-resolving model. It runs in real time on one core, every number traces to a cited formula, and the physics is the teachable part.
  - *Alternative rejected:* an axisymmetric numerical model (Rotunno–Emanuel 1987). It is too costly per frame, and its results are hard to pin to hand-computed values.
- **Moist thermodynamics stays in `simbiguity-weather`, coupled by the caller.** Engines never depend on engines. Potential intensity needs two things weather already provides, and the hurricanes engine takes them as plain inputs:
  - the air–sea enthalpy disequilibrium `k*_s − k`, from `saturation_mixing_ratio`, `latent_heat_vapourisation` and `saturation_vapour_pressure` in `crates/simbiguity-weather/src/moist.rs` and `derived.rs`;
  - the outflow temperature `T_o`, from `Sounding::temperature_at` at the tropopause.

  `hurricanes::potential_intensity(ck_over_cd, sst_k, outflow_k, enthalpy_disequilibrium_j_kg)` therefore does no moist thermodynamics itself. The bridge does the coupling, so Clausius–Clapeyron is not duplicated.
- **Intensity evolution:** the maximum wind relaxes toward the local potential intensity with an e-folding time over warm water (stated, citable, adjustable). Over land it switches to Kaplan & DeMaria (1995) exponential decay toward a background wind:
  - `V(t) = V_b + (R·V₀ − V_b)·e^(−αt)`;
  - `V_b = 26.7 kt`, `R = 0.9`, `α = 0.095 h⁻¹`.

  The caller supplies SST, the land mask and a steering-flow track as plain slices and closures, or uses a preset.
- **Wind field:**
  - Holland gradient wind `V(r) = √((B/ρ)(R_m/r)^B Δp e^{−(R_m/r)^B} + r²f²/4) − rf/2`;
  - a surface-reduction factor and an inflow angle (cited values);
  - a translation asymmetry that adds a fraction of the storm's forward speed on the right of the track (left in the Southern Hemisphere).

  The hemisphere follows the sign of `f = 2Ω sin φ`.
- **Rainbands and eye for rendering:** the engine outputs a rain-rate and cloud-coverage field. It is logarithmic-spiral principal and outer bands (pitch angle as a parameter) plus an eyewall ring, with a clear eye inside `≈ 0.5 R_m`. It is seeded through `Rng` for band texture. The renderer only sees a coverage texture.
- **Storm surge:** a first-order estimate at a coast point, clearly labelled as such:
  - inverse barometer `Δη = Δp/(ρ_w g)`;
  - steady wind setup over a shelf of width L and depth h: `Δη = τL/(ρ_w g h)`, with `τ = ρ_a C_d U²` and `C_d` capped at 2.5e-3 (Powell et al. 2003).

  A caller that wants real surge dynamics can feed the engine's wind stress and pressure fields into `simbiguity-rivers` shallow water through plain slices. That coupling is described in docs, not built here.
- **Rendering needs one generic addition.** `CloudLayer` today has uniform `cover` driven by a noise threshold. The plan adds an optional **2D coverage map** (texture id plus world extent) to `CloudLayer` in `crates/simbiguity-render/src/clouds.rs` and the cloud shader, multiplied into the existing coverage term. It is generic (any demo can paint cloud where its simulation says) and defaults to off, so existing scenes are byte-identical. No hurricane-specific code goes into render.

## Implementation

### 1. Engine crate: Coriolis, gradient wind, Holland profile, warm core

**New file**: `crates/simbiguity-hurricanes/Cargo.toml` (new)

**New file**: `crates/simbiguity-hurricanes/src/lib.rs` (new)

**New file**: `crates/simbiguity-hurricanes/src/error.rs` (new: `HurricaneError`)

**New file**: `crates/simbiguity-hurricanes/src/vortex.rs` (new)

**New file**: `crates/simbiguity-hurricanes/src/balance.rs` (new)

- `balance.rs`:
  - `coriolis_parameter(lat)`;
  - `gradient_wind(dp_dr, r, f, rho)`, the cyclonic root;
  - `cyclostrophic_wind` and `geostrophic_wind`;
  - `rossby_number(V, r, f)`;
  - `hydrostatic_warm_core_pressure_drop(p_surface, p_top, mean_t, warm_anomaly)`, the hypsometric equation with fixed top-level height.
- `vortex.rs`: `HollandVortex { central_pressure, ambient_pressure, rmax, b, lat }` with `pressure_at(r)`, `gradient_wind_at(r)` and `surface_wind_at(x, y, translation)`. The default ambient pressure is `1010 hPa`.

### 2. Intensity, landfall decay, pressure–wind and surge

**New file**: `crates/simbiguity-hurricanes/src/intensity.rs` (new)

**New file**: `crates/simbiguity-hurricanes/src/surge.rs` (new)

**New file**: `crates/simbiguity-hurricanes/src/storm.rs` (new)

- `intensity.rs`:
  - `potential_intensity(ck_over_cd, sst_k, outflow_k, dk)` = `√((C_k/C_d)·(T_s − T_o)/T_o·Δk)`;
  - `atkinson_holliday_vmax_kt(pc_hpa)` = `6.7·(1010 − p_c)^0.644`;
  - `kaplan_demaria_decay(v0, hours)`;
  - Saffir–Simpson category.
- `surge.rs`: `inverse_barometer`, `wind_setup` and `surge_estimate` at a coast point.
- `storm.rs`: `Storm` implements `Simulation` + `Snapshot`.
  - Fixed `dt`, seeded `Rng`.
  - Inputs: track steering closure, SST slice, land mask, and the caller-supplied `dk` and `T_o`.
  - Outputs: wind, pressure, rain-rate and coverage grids, plus point queries `wind_at`, `pressure_at`, `rain_rate_at`, `surge_at(coast_point)` and `category()`.

### 3. Rendering support: generic cloud coverage map

**File**: `crates/simbiguity-render/src/clouds.rs`

- Add `coverage_map: Option<(TextureId, [f64; 4] /* world xmin, zmin, xmax, zmax */)>` to `CloudLayer`, and its uniform slot.
- Multiply it into `density_at` (CPU) and the cloud fragment shader `site/js/shaders/clouds.frag` (GPU). Keep both in parity through the existing `xtask shader-parity-ref` flow.
- Test: with no map, the `CloudLayer::uniforms` output is byte-identical to today's.

### 4. Register the new engine (copy the glaciers checklist)

**File**: `repo-rules/src/architecture_tests.rs`

- Add `("simbiguity-hurricanes", Layer::Engine)`.
- `ARCHITECTURE.md`: diagram and the Layer-3 and Layer-6 rows.
- `crates/simbiguity/Cargo.toml`: `hurricanes = ["dep:simbiguity-hurricanes", "core"]`, a `std` pass-through and the optional dependency.
- `crates/simbiguity/src/lib.rs`: re-export plus prelude.
- Per-entry files:
  - `crates/simbiguity-hurricanes/capabilities/*.toml` (new): gradient-wind/Holland vortex; potential intensity and decay; surge estimate;
  - `crates/simbiguity-hurricanes/timing-inventory.toml` (new);
  - `api/simbiguity-hurricanes.txt` and `api/simbiguity-hurricanes-wasm.txt` (new, from `xtask public-api`);
  - `changelog.d/hurricanes.md` (new).
- Bridge registration:
  - `scripts/build-site.sh` bridges list;
  - `.wasm` and `.simd.wasm` entries in `repo-rules/src/check_budgets_tests.rs`;
  - the crate in `repo-rules/src/realtime_budget_gate_tests.rs`;
  - `site/pkg-budget/simbiguity_hurricanes_wasm.txt` (new).

### 5. WASM bridge: storm from orbit and from the eye

**New file**: `crates/simbiguity-hurricanes-wasm/Cargo.toml` (new), `src/lib.rs`, `src/scene.rs`, `src/presets.rs`, `src/readouts.rs`, `src/tests.rs` (new)

Dependencies: `simbiguity-hurricanes`, `simbiguity-weather` (PI inputs: `saturation_mixing_ratio`, `latent_heat_vapourisation`, `Sounding::hot_humid_thunderhead()` → tropopause `T_o`), `simbiguity-render`, `simbiguity-math`, `simbiguity-core`.

`hurricanes_*` C-ABI: new, preset, step, set SST, set track, landfall, camera mode, readouts and `hurricanes_fingerprint`.

The scene:
- `OceanLayer` sea surface, with wind-driven roughness from engine winds;
- volumetric `CloudLayer` with the storm's coverage map and a tall `CloudType` for the eyewall;
- coastline terrain;
- `Look::realistic()` with `HdrPipeline` bloom and auto-exposure;
- two cameras: an orbit view about 400 km up, and an eye "stadium" view at 3 km looking up the eyewall.

### 6. Demo page

**New file**: `site/demos/hurricanes/index.html`, `demo.js`, `demo.toml`, `thumb.png` (new); `site/js/engines/hurricanes.js` + generated `hurricanes.exports.js` (new); `site/integration/hurricanes-wasm.test.js` (new); entry in `site/demos/manifest.json` (or generated from `demo.toml`)

- Controls: SST, outflow temperature, latitude (it flips the spin at the equator), forward speed, and a "steer ashore" button.
- Readouts: central pressure, maximum wind, Saffir–Simpson category, potential intensity, R_max, and surge at the marked town.
- A radial-profile chart of V(r) and p(r) is a small canvas chart modelled on `site/demos/glaciers/profile-chart.js`.
- All drawing goes through `WebGL2Executor`.

## Reused existing code

- `saturation_mixing_ratio`, `latent_heat_vapourisation`, `moist_lapse_rate` (`crates/simbiguity-weather/src/moist.rs`), `saturation_vapour_pressure` (`crates/simbiguity-weather/src/derived.rs`), and `Sounding::temperature_at` / `Sounding::hot_humid_thunderhead` (`crates/simbiguity-weather/src/moist/sounding.rs`). Bridge-side only.
- `CloudLayer`, `CloudType`, `CloudNoiseVolume`, `march_cloud_ray`, `density_at` from `crates/simbiguity-render/src/clouds.rs`; `OceanLayer` from `crates/simbiguity-render/src/ocean.rs`; `HdrPipeline`, `Look::realistic`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `Simulation`, `Snapshot` (`crates/simbiguity-core/src/simulation.rs`), `Rng` (`crates/simbiguity-core/src/rng.rs`), `measure_interleaved_ratio` (`crates/simbiguity-core/src/timing.rs`)
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`; `exp`, `powf`, `sqrt`, `sin`, `atan2` from `crates/simbiguity-math/src/float.rs`
- Demo/bridge layout from `crates/simbiguity-glaciers-wasm/src/` and `site/demos/glaciers/` (`profile-chart.js`, `readouts.js`); `WebGL2Executor` in `site/js/webgl2-executor.js`; `bindOrbitZoom` in `site/js/orbit-input.js`
- Existing-implementation survey: nothing equivalent exists. A grep for `coriolis|cyclone|hurricane|Holland|potential_intensity` finds only a comment about "hurricane gusts" in `crates/simbiguity-plants/src/grass.rs`. Weather has parcel and moist thermodynamics but no rotation, vortex or intensity model, and render clouds have no spatial coverage map.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `coriolis_parameter_at_45n` | 1.0313e-4 s⁻¹ | ±1e-8 | required | f = 2Ω sin φ, Ω = 7.2921159e-5 rad/s; inertial period 16.92 h |
| `holland_cyclostrophic_vmax` | 48.98 m/s | ±0.01 | required | √(BΔp/(ρe)), B = 1.5, Δp = 50 hPa, ρ = 1.15 kg/m³ |
| `holland_gradient_wind_at_rmax_20n` | 47.99 m/s | ±0.01 | required | with Coriolis, R_m = 40 km, φ = 20° N (f = 4.988e-5) |
| `holland_gradient_wind_at_two_rmax` | 38.29 m/s | ±0.01 | required | same storm at r = 80 km |
| `holland_pressure_at_rmax` | 968.39 hPa | ±0.01 | required | p_c + Δp/e, p_c = 950, Δp = 50 hPa |
| `eye_is_calm` | <= 0.1 | — | required | V(0.1 R_m) ÷ V(R_m) |
| `warm_core_lowers_surface_pressure` | 29.9 hPa | ±0.2 | required | hypsometric, 1000–200 hPa column, T̄ 260 → 265 K, 200 hPa height fixed |
| `emanuel_potential_intensity` | 73.48 m/s | ±0.01 | required | C_k/C_d = 0.9, T_s = 300 K, T_o = 200 K, Δk = 12 000 J/kg |
| `atkinson_holliday_950_hpa` | 93.58 kt | ±0.01 | required | 6.7·(1010 − 950)^0.644 |
| `kaplan_demaria_24h_inland` | 33.17 kt | ±0.01 | required | V₀ = 100 kt, 24 h after landfall |
| `inverse_barometer_50_hpa` | 0.497 m | ±0.001 | required | Δp/(ρ_w g), ρ_w = 1025, g = 9.81 |
| `wind_setup_on_shelf` | 3.73 m | ±0.01 | required | τ = 1.2·2.5e-3·50² = 7.5 Pa, L = 100 km, h = 20 m |
| `southern_hemisphere_spins_clockwise` | < 0 | — | required | sign of relative vorticity at R_m for φ = −20° |
| `storm_intensifies_toward_pi_over_warm_sea` | 1.0 | ±5% | target | V_max ÷ PI after 5 e-folding times over constant 29 °C SST |
| `storm_snapshot_bit_exact` | 0 | exact | required | snapshot restore and replay hash difference |
| `cloud_layer_without_map_unchanged` | 0 | exact | required | `CloudLayer::uniforms` byte diff vs today when `coverage_map` is `None` |
| `storm_256x256_step` | <= 2.0 ms | — | target | one step of wind, pressure and rain grids (`#[ignore = "realtime_budget"]`, timing-inventory.toml) |

## Scenarios to Demonstrate

- **From orbit:** a Category 4 storm over a 29 °C Caribbean-blue sea, with spiral rainbands wrapping into a sharp eyewall around a clear eye and the sunlit cloud tops in HDR.
- **Inside the eye:** the camera at 3 km in the calm eye looks up at the sloping stadium eyewall, with blue sky overhead and the wind readout near zero.
- **SST sweep:** dragging SST from 26 °C to 31 °C raises the potential-intensity readout and the storm deepens toward it. Setting the outflow colder does the same.
- **Landfall:** steering the storm ashore makes the winds decay along the Kaplan–DeMaria curve, the eye fill and the bands fray, while the surge gauge at the coastal town peaks on the right-front quadrant.
- **Across the equator:** setting the latitude to −20° spins the storm clockwise, and the latitude-0 preset refuses to spin up (f = 0).