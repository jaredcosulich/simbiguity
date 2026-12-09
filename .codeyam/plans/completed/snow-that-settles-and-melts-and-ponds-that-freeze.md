---
title: "Snow that settles and melts, and ponds that freeze"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
---

## Summary

Cold changes the world: snow settles on the tops of things and not their sides, slides off steep roofs, compacts and sparkles, then melts first on sunny south-facing slopes and dark surfaces; ponds freeze from the top down, thickening fastest on the first cold nights; frost forms on clear nights. simbiguity's weather produces temperature and precipitation, and its thermal engine knows heat flow, but nothing models snow or ice. This plan adds a new engine, **`simbiguity-snow`**: snowfall accumulation by exposure and slope, settling and densification of the snowpack, melting by a **surface energy balance** (sun absorbed according to snow's high albedo, air temperature, wind), and **lake ice growth by Stefan's law**. The renderer gets a snow material (very high albedo, glinting crystals, soft subsurface look) and snow-cover masks that blend onto any surface.

## Key Decisions

- **Accumulation on a coverage map**: each surface element receives snowfall by its upward exposure (`max(0, n·up)`) and sky visibility (reusing the idea of the weathering plan's sheltering term), loses it on slopes steeper than about 50° (snow's critical angle, cited), and wind drifts it to lee sides by a simple redistribution. Snow from rain falls at temperatures below about +1 °C (a cited rain–snow threshold).
- **Snowpack density** from fresh-snow density by temperature (Hedstrom & Pomeroy 1998) and compaction over time (Anderson 1976), so depth and water content are both tracked: depth falls while water equivalent stays.
- **Melt by energy balance**: absorbed shortwave `(1 − α)·S` with albedo decaying from 0.85 (fresh) to 0.5 (old) as cited, longwave and sensible heat from the air; energy beyond warming the pack to 0 °C melts at `L_f = 334 kJ/kg`. Inputs are numbers from sky and weather passed by the bridge.
- **Ice by Stefan's law** `h = √(2·k_ice·ΔT·t / (ρ_ice·L_f))` integrated with freezing degree-days, with a cited snow-insulation correction; thawing in reverse.
- **Rendering**: a snow material entry (albedo, roughness, glint) in the catalog; glints as a sparse sparkle term in `pbr.frag`; snow masks blend over existing materials in the shader by coverage — logic and masks from Rust.

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-snow/src/lib.rs`

`SnowCover` (per-element depth, density, age, liquid water), `step(dt, weather_inputs)`, `Ice` (thickness), modules `accumulate.rs`, `pack.rs`, `melt.rs`, `ice.rs` (all new); `crates/simbiguity-snow/Cargo.toml` and `crates/simbiguity-snow/capabilities.toml` (new); registered in `xtask/src/architecture_tests.rs`, `ARCHITECTURE.md` and `crates/simbiguity/src/lib.rs`.

### 2. Catalog

**File**: `crates/simbiguity-materials/src/catalog.rs`

Add fresh snow, old snow and ice with cited density, albedo, conductivity, specific heat and latent heat.

### 3. Rendering

**File**: `site/js/shaders/pbr.frag`

Coverage-blended snow layer and sparkle; masks uploaded by the bridge.

### 4. Demo

**New file**: `site/demos/winter/index.html`

A garden through a winter week: snowfall, a pond freezing, a sunny thaw on the south side of a roof.

## Reused existing code

- `WeatherSim` from `crates/simbiguity-weather/src/evolve.rs` (temperature, precipitation, wind — via the bridge)
- `sunlight` and `solar_position` from `crates/simbiguity-sky/src/atmosphere.rs` and `crates/simbiguity-sky/src/sun.rs` (via the bridge)
- `Heat` (conductivity, specific heat) from `crates/simbiguity-materials/src/lib.rs`
- `TriMesh` normals from `crates/simbiguity-geometry/src/trimesh.rs` for exposure
- the thermal network ideas in `crates/simbiguity-thermal/src/network.rs` (re-implemented; engines may not depend on each other)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `stefan_ice_after_one_day_minus_10c` | 11.1 cm | ±1% | required | k = 2.2 W/(m·K), ρ = 917 kg/m³, L = 334 kJ/kg |
| `ice_thickness_grows_as_sqrt_time` | 2.0 | ±1% | required | 4 days vs 1 day |
| `snow_water_equivalent_conserved_by_compaction` | 0 | ≤ 1e-9 | required | relative SWE change with no melt |
| `melt_energy_per_kilogram` | 334 kJ | ±0.1% | required | 1 kg at 0 °C |
| `no_snow_on_vertical_walls` | 0 | 0 | required | n·up = 0 |
| `fresh_snow_ten_cm_is_ten_mm_water` | 10 mm | ±1e-6 | required | density 100 kg/m³ |
| `snow_deterministic` | 0 | 0 | required | native vs WASM |

## Scenarios to Demonstrate

- Overnight snowfall: roofs and fence tops white, walls bare
- Sunny thaw: south-facing roof clears first, north side stays white
- A pond freezing over five cold nights
- Steep roof shedding its snow
- A warm day: no snow, rain instead