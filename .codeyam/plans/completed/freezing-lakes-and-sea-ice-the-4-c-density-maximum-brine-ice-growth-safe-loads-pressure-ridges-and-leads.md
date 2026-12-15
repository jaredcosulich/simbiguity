---
title: "Freezing lakes and sea ice: the 4 °C density maximum, brine, ice growth, safe loads, pressure ridges and leads"
mode: ui
createdAt: "2026-12-15T13:51:33Z"
source: manual
dependsOn: ["perf--one-command-creates-a-complete-new-engine-cargo-xtask-new-engine-with-every-registry-entry-sorted-lists-and-a"]
---

## Summary

The winter garden (`site/demos/winter/`, `simbiguity-snow`) can already freeze a small pond with Stefan's square-root law under a snow blanket. It cannot explain why a lake freezes from the top while its bottom stays at 4 °C, why the sea freezes at −1.9 °C and leaves salty brine behind, how thick ice must be to walk or drive on, or why sea ice piles into pressure ridges and splits into open leads. This plan adds a new Layer-3 engine, **`simbiguity-ice`** (floating ice covers on lakes and seas), with four parts:

- **Water column:** a vertical lake or ocean column whose density depends on temperature and salinity, with the freshwater density maximum at 3.98 °C, autumn turnover and inverse stratification under ice.
- **Ice growth:** salinity-dependent freezing point, ice growth from freezing degree-days (Stefan with textbook constants, plus the Anderson 1961 lake and Lebedev 1938 sea-ice empirical fits), snow insulation and snow-ice flooding, and brine rejection with brine-volume fraction.
- **Load safety:** Gold's safe-load rule P = A h².
- **Ice drift:** a 2D wind-driven ice field with free drift, ridging that conserves volume, and leads that open on divergence.

Its showcase (`site/demos/frozen-lake/`, `simbiguity-render` + `WebGL2Executor`) is a photoreal 3D frozen lake. Clear black ice shows dark water beneath it, with trapped bubbles and white snow-ice patches. Snow drifts lie on top, cracks spread, and a cut-away wall shows the temperature profile from 0 °C under the ice to 4 °C at the bed. Walkers, a snowmobile and a car turn green or red as the user drags the ice thickness past Gold's limits. A sea-ice preset switches to a salty polar sea, where wind pushes floes into ridges and pulls open steaming leads.

## Key Decisions

- **New engine, coupled to `simbiguity-snow` only through the caller.** `simbiguity-snow` keeps its closed-form `stefan_thickness` and lumped `Ice` slab for garden ponds. `simbiguity-ice` adds what that slab cannot hold: a resolved water column under the ice, salinity, brine, load safety and 2D ice dynamics. Engines never depend on each other. The new crate states the Stefan constants itself (k_ice = 2.2 W/m·K, ρ_ice = 917 kg/m³, L_f = 334 kJ/kg, the same values snow cites), and the *bridge* test checks `simbiguity_ice` against `simbiguity_snow::stefan_thickness`, so the two can never drift apart. Snow depth and density on the ice come from the caller. The demo bridge uses `simbiguity_snow::fresh_snow_density` and `snow_conductivity`. Considered: growing `simbiguity-snow` into lakes and sea ice. Rejected because it mixes snowpack and crystal growth with limnology and sea-ice mechanics. Considered: building the column on `simbiguity-thermal`'s lumped network. Rejected because that is an engine-to-engine dependency, and a column with phase change and convective adjustment is a different solver.
- **Equations of state from standards bodies.** Fresh-water density uses Tanaka et al. (2001, CIPM), with its maximum at 3.983 °C. Seawater uses UNESCO EOS-80 (Millero & Poisson 1981). The freezing point is `T_f(S, p) = −0.0575 S + 1.710523e-3 S^1.5 − 2.154996e-4 S² − 7.53e-4 p` (UNESCO 1983), which gives −1.92 °C at S = 35 (the "−1.8 °C" rule of thumb is for S ≈ 32). Above S ≈ 24.7 psu the density maximum drops below the freezing point, so seawater does not form a 4 °C bottom layer.
- **The column is a 1D finite-volume enthalpy model.** It handles implicit vertical diffusion (tridiagonal, unconditionally stable), convective adjustment (mixing unstable neighbours, which produces autumn turnover), and an ice/snow slab on top. Ice grows from the heat flux through the snow and ice resistance `h_s/k_s + h_i/k_i`, using the salinity-dependent T_f at the base. Rejected salt is added to the top water cell, which drives haline convection under sea ice. Bulk ice salinity follows Cox & Weeks (1988) growth-rate dependence. Brine-volume fraction follows Frankenstein & Garner (1967) `ν_b = S_i (49.185/|T| + 0.532) ‰`. This includes Golden's "rule of fives": 5 ‰, −5 °C, ~5% brine is the permeability threshold.
- **The closed forms are kept as teaching references.** These are `stefan_thickness_from_fdd(fdd)` (α = 3.52 cm per √(°C·day)), `anderson_1961_thickness_cm(fdd)` (`h² + 5.1h = 6.7·FDD`), `lebedev_thickness_cm(fdd)` (`1.33·FDD^0.58`) and `snow_equivalent_ice_m`. Tests compare the column solver against them.
- **Safety uses Gold (1971) `P = A h²`** (P in kg, h in cm). A = 3.5 kg/cm² is the conservative recommended value and A = 17.5 marks typical failure. White or snow ice counts at half its thickness (common practice, cited as such). The function returns a load class (person / snowmobile / car / light truck) for the demo badges. The bridge and demo state plainly that this is a teaching rule, not safety advice.
- **Sea-ice dynamics use a two-category area/thickness grid** (ice concentration A and mean thickness h per cell). Free-drift velocity comes from balancing quadratic air and water stresses, `U_i/U_a = √(ρ_a C_a / (ρ_w C_w))` ≈ 1.7% (Nansen's ~2% rule), turned 20–40° by an Ekman angle parameter. Transport is upwind and conserves mass. Convergence first closes open water, then turns thin ice into ridges (ridge thickness factor 5, Thorndike et al. 1975 / Hibler 1980 redistribution) and conserves ice volume exactly. Divergence opens leads (A < 1), and lead cells refreeze through the column model. Viscous-plastic rheology is out of scope and could be a later plan.
- **Usable alone or inside a game:** implements `Simulation` + `Snapshot` (fixed step, bit-exact save/restore), uses a seeded `Rng` for crack and lead initiation noise, and offers point queries (`thickness_at`, `safe_load_at`, `temperature_profile`) with plain numbers in and out. A realtime-budget test is listed in `crates/simbiguity-ice/timing-inventory.toml`.

## Implementation

### 1. New engine `simbiguity-ice`

**New file**: `crates/simbiguity-ice/Cargo.toml` (new). Layer-3 `#![no_std]` + `alloc`, opt-in `std`, path dependencies only on `simbiguity-math` and `simbiguity-core`.

**New file**: `crates/simbiguity-ice/src/lib.rs` (new). Modules:
- `water.rs`: Tanaka and EOS-80 density, freezing point, temperature of maximum density.
- `column.rs`: `IceColumn` enthalpy and convective-adjustment column with ice and snow on top, implementing `Simulation` + `Snapshot`.
- `growth.rs`: the Stefan, Anderson and Lebedev references and snow-equivalent thickness.
- `brine.rs`: bulk salinity, brine volume, salt rejection flux.
- `snow_load.rs`: freeboard and the snow-ice flooding threshold.
- `safety.rs`: Gold `P = A h²`, load classes.
- `pack.rs`: `IcePack` 2D free drift, ridging, leads.
- `error.rs`: `IceError`.

**New file**: `crates/simbiguity-ice/tests/acceptance.rs` (new). Every Acceptance Value below, each with a learner-facing `///` description.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`. Add `("simbiguity-ice", Layer::Engine)` to `LAYER_TABLE`.

The glaciers checklist (`git show --stat 20e4d48d`, with the per-entry split from 943a5b9d):
- `ARCHITECTURE.md` (diagram, engine and bridge rows)
- `crates/simbiguity/Cargo.toml` (`ice` feature, optional dependency, `std` pass-through)
- `crates/simbiguity/src/lib.rs` (re-export + prelude)
- `crates/simbiguity-ice/capabilities/*.toml` (new): lake stratification and turnover; seawater freezing and brine; ice growth by freezing degree-days with snow; Gold safe load; free drift, ridges and leads
- `crates/simbiguity-ice/timing-inventory.toml` (new)
- `api/simbiguity-ice.txt` and `api/simbiguity-ice-wasm.txt` (new, `cargo run -p xtask -- public-api`)
- `changelog.d/frozen-lakes-sea-ice.md` (new)
- `repo-rules/src/realtime_budget_gate_tests.rs`
- `repo-rules/src/check_budgets_tests.rs`
- `scripts/build-site.sh`
- `site/pkg-budget/simbiguity_ice_wasm.txt` (new)
- `docs/wasm-size-report.md`
- `site/docs/browser-api.md`

### 3. WASM bridge `simbiguity-ice-wasm`

**New file**: `crates/simbiguity-ice-wasm/Cargo.toml` (new). Depends on `simbiguity-ice`, `simbiguity-snow` (snow density and conductivity on the ice, plus the Stefan cross-check), `simbiguity-core`, `simbiguity-math`, `simbiguity-render`, `simbiguity-texture` (crack and bubble noise).

**New file**: `crates/simbiguity-ice-wasm/src/lib.rs` (new). C ABI `ice_*`: `ice_new`, `ice_set_weather` (air temperature, wind, snowfall), `ice_set_salinity`, `ice_set_load`, `ice_advance`, `ice_orbit`/`ice_zoom`, `ice_encode`, mesh/texture exports (glaciers pattern), `ice_profile_ptr` (cut-away temperature and salinity profile), `ice_readouts`, `ice_fingerprint`.

Rendering:
- Black ice is a thin slab with `Material::with_transmission` + `with_ior(1.31)` + `with_attenuation`, over dark water, with bubble strings baked into the albedo.
- Snow ice and snow drifts use `with_snow` / `with_subsurface`.
- Cracks are a baked normal and albedo texture.
- The cut-away wall carries a temperature colour ramp.
- Lead steam (sea preset) uses `DensityVolume` fog.

`tests.rs` holds native unit tests, including the `simbiguity_snow::stefan_thickness` cross-check.

### 4. Frozen-lake showcase

**New file**: `site/demos/frozen-lake/index.html` (new), with `demo.js`, `controller.js`, `controls.js`, `state.js`, `readouts.js`, `profile-chart.js` (each with a `.test.js`), `demo.toml`, `thumb.png`. Also an entry in `site/demos/manifest.json`, `site/js/engines/ice.js` + generated `ice.exports.js` (`cargo run -p xtask -- exports`) + `ice.test.js`, `site/js/ice-bridge.js` + test, and `site/integration/ice-wasm.test.js`.

Presets:
- **Autumn turnover**
- **First black ice**
- **Snow on the ice: slower growth and flooding**
- **Is it safe? (Gold's rule)**
- **Polar sea: brine, ridges and leads**

Controls: air temperature, wind, snowfall, salinity, the load to place, and time speed.

## Reused existing code

- `Simulation`, `Snapshot`, `Seconds` from `crates/simbiguity-core/src/simulation.rs`; `Rng` from `crates/simbiguity-core/src/rng.rs`; `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `sqrt`, `exp`, `ln`, `powf`, `sin_cos` from `crates/simbiguity-math/src/float.rs`; `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `stefan_thickness`, `fresh_snow_density`, `snow_conductivity`, `DEFAULT_ICE_CONDUCTIVITY`, `DEFAULT_ICE_DENSITY`, `LATENT_HEAT_FUSION_J_PER_KG` from `crates/simbiguity-snow/src/lib.rs` (bridge only: snow inputs and the cross-check test)
- `Material::with_transmission`, `with_ior`, `with_attenuation`, `with_snow`, `with_subsurface` from `crates/simbiguity-render/src/scene.rs`; `DensityVolume`, `Medium` from `crates/simbiguity-render/src/media.rs`; `Scene`, `Mesh`, `OrbitCamera`, `Look`, `HdrPipeline`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `Noise` from `crates/simbiguity-texture/src/noise.rs` (bridge only: crack and bubble textures)
- `WebGL2Executor` from `site/js/webgl2-executor.js`; `bindOrbitZoom` from `site/js/orbit-input.js`
- Pattern to copy: `crates/simbiguity-glaciers-wasm/src/` and `site/demos/glaciers/`
- Existing-implementation survey: `crates/simbiguity-snow/src/ice.rs` covers closed-form Stefan growth with snow insulation for a lumped pond slab (`Ice`, shown in `site/demos/winter/`). The new crate reuses its constants and cross-checks against it rather than duplicating its API. `simbiguity-thermal` is a lumped RC network with no water column or phase change. `simbiguity-glaciers` is shallow-ice flow on land. `simbiguity-moisture` is capillary wetting of porous sheets. Nothing models water density maxima, turnover, salinity, brine, ice load capacity or drifting pack ice.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `stefan_thickness_100_freezing_degree_days` | 0.3523 m | ±1e-4 relative | required | `√(2 k ΔT t/(ρ L))`, k = 2.2, ρ = 917, L = 334 kJ/kg, 100 °C·days; the bridge test asserts equality with `simbiguity_snow::stefan_thickness` |
| `column_solver_matches_stefan` | 1.0 | ±3% | target | column-model ice ÷ Stefan after 100 °C·days of bare ice at −10 °C over 0 °C water |
| `anderson_1961_lake_ice` | 23.46 cm | ±0.01 cm | required | positive root of `h² + 5.1h = 6.7·FDD`, FDD = 100 |
| `lebedev_sea_ice_1000_fdd` | 73.09 cm | ±0.01 cm | required | `1.33·FDD^0.58`, FDD = 1000 |
| `fresh_water_density_maximum` | 3.98 °C | ±0.05 °C | required | argmax of the Tanaka (2001) density |
| `seawater_freezing_point_35_psu` | -1.922 °C | ±0.001 °C | required | UNESCO 1983, S = 35, surface pressure |
| `max_density_meets_freezing_point` | 24.7 psu | ±0.5 psu | target | salinity where T_ρmax = T_f (EOS-80) |
| `ice_covered_lake_inverse_stratification` | 3.98 °C | ±0.1 °C | target | bed temperature under 30 cm of ice after 60 cold days; the top water cell is at 0 °C ± 0.05 |
| `autumn_cooling_turns_over_column` | <= 0.05 °C | — | target | top-to-bottom spread when the surface first crosses 4 °C (full mixing) |
| `snow_equivalent_ice_thickness` | 1.10 m | ±1e-9 relative | required | 10 cm of snow (k = 0.20) insulates like 1.10 m of ice (k = 2.2) |
| `snow_flooding_threshold` | 0.083 m | ±1e-9 relative | required | snow depth that sinks 30 cm of ice to the waterline, ρ_w = 1000, ρ_i = 917, ρ_s = 300 |
| `rule_of_fives_brine_volume` | 51.85 ‰ | ±0.01 ‰ | required | Frankenstein & Garner, S_i = 5 ‰, T = −5 °C |
| `gold_safe_load_20_cm` | 1400 kg | ±1e-9 relative | required | `P = 3.5 · 20²`, clear black ice; snow ice counts half |
| `free_drift_wind_factor` | 0.01663 | ±1e-5 | required | `√(ρ_a C_a/(ρ_w C_w))`, 1.3 · 1.2e-3 / (1026 · 5.5e-3) |
| `ridging_conserves_ice_volume` | 0 | ≤ 1e-12 relative | required | Σ A·h before and after a converging wind event |
| `divergence_opens_leads` | > 0 | — | required | open-water fraction rises under diverging wind |
| `ice_deterministic_replay` | 0 | — | required | bit-exact snapshot restore and replay hash difference |
| `ice_pack_256x256_step` | <= 4 ms | — | advisory | one pack step plus lead refreezing columns, `#[ignore = "realtime_budget"]` |

## Scenarios to Demonstrate

- **Autumn turnover to inverse stratification:** the cut-away profile cools uniformly to 4 °C as the whole lake mixes, then stratifies with 0 °C water under new ice and 4 °C water resting on the bed.
- **First black ice and a safety check:** clear, glassy black ice where you can see the dark water and rising bubble strings below. As it thickens the walker badge turns green at ~10 cm and the car badge at ~20 cm (Gold, A = 3.5), with the "not safety advice" note visible.
- **Snow slows the freeze and floods the ice:** heavy snowfall slows ice growth (the readout shows snow's ice-equivalent thickness), then pushes the ice below the waterline. Slush seeps up and refreezes as white snow ice.
- **Polar sea:** at 35 psu the sea freezes at −1.92 °C, brine drains from the growing ice and sinks, and the brine-volume readout crosses the "rule of fives" permeability line.
- **Wind on the pack:** onshore wind piles floes into pressure ridges along the coast while offshore wind opens steaming leads that refreeze within hours.