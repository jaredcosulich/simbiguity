---
title: "Moist air: dew, fog, rising air parcels and how tall a cumulus cloud grows"
mode: ui
createdAt: "2026-12-14T13:58:45Z"
source: manual
---

## Summary

Clouds, dew and fog all come from one idea: air holds a limited amount of water
vapour, set by temperature, and when air cools to its dew point the extra condenses.
`simbiguity-weather` has `saturation_vapour_pressure` and `dew_point`
(`crates/simbiguity-weather/src/derived.rs`), and the renderer already places cloud
bases with Espy's rule (`crates/simbiguity-render/src/clouds.rs`), but no engine
follows a rising parcel of air. This plan adds an atmospheric-moisture module to
`simbiguity-weather`: dry and moist adiabatic lapse rates, the lifting condensation
level, a parcel rising through a temperature profile (so a cumulus stops where its
parcel is no longer buoyant, and a hot humid day grows a thunderhead), dew and
radiation fog on a clear night, and a sealed jar that evaporates to saturation.

## Key Decisions

- **Parcel theory** with a caller-supplied (or weather-derived) temperature and
  humidity profile; the cloud top is the equilibrium level and convective potential
  energy (CAPE) says how violent it is.
- **The physics moves to the engine**: the renderer's Espy constant stays as is
  (presentation cannot depend on an engine), but the bridge can pass the engine's
  LCL as a number instead.
- **Dew and fog** from a surface energy balance on a clear night (net longwave loss)
  reaching the dew point; deposition becomes frost below 0 °C (a number
  `simbiguity-snow` can take).
- **The water cycle in a jar** as a closed-box evaporation model (vapour flux by
  the existing Magnus law) to show saturation and condensation on a cool lid.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Moist-air module

**New file**: `crates/simbiguity-weather/src/moist.rs`

`dry_lapse_rate()`, `moist_lapse_rate(t, p)`, `lifting_condensation_level(t, td)`
(exact iterative plus Espy), `Sounding`, `Parcel::lift(sounding) -> ParcelResult`
(LCL, LFC, equilibrium level, CAPE), `NightSurface` (dew/fog/frost stepping),
`ClosedJar` (evaporation to saturation, implements `Simulation`). Export from
`crates/simbiguity-weather/src/lib.rs`; list in `crates/simbiguity-weather/capabilities.toml`;
regenerate `api/simbiguity-weather.txt`; note in `CHANGELOG.md`.

### 2. Bridge and demo

**New file**: `crates/simbiguity-weather-wasm/src/lib.rs`

**New file**: `site/demos/clouds/index.html`

A skew-T-style diagram where you drag the surface temperature and dew point and see
the parcel's path, cloud base and cloud top drawn as a cumulus; a clear-night panel
where dew then fog forms; the sealed jar.

## Reused existing code

- `saturation_vapour_pressure`, `dew_point`, `relative_humidity` from `crates/simbiguity-weather/src/derived.rs`
- Espy LCL as written in `crates/simbiguity-render/src/clouds.rs` (cross-check, not a dependency)
- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `dry_adiabatic_lapse_rate` | 9.77 K/km | ±0.01 | required | g/cp, cp = 1004 J/kg/K |
| `moist_lapse_rate_at_20c_1000hpa` | 4.3 K/km | ±0.3 | target | saturated pseudo-adiabat |
| `espy_cloud_base` | 1250 m | ±60 m | target | T = 25 °C, Td = 15 °C |
| `closed_jar_reaches_saturation` | 1.0 | ±0.01 | required | relative humidity at equilibrium |
| `no_dew_above_dew_point` | 0 | 0 | required | surface warmer than Td |
| `stable_sounding_has_no_cape` | 0 | ≤ 1e-9 J/kg | required | isothermal profile |

## Scenarios to Demonstrate

- A fair-weather cumulus day: flat bases at the LCL, low tops
- A hot humid afternoon: large CAPE, a towering cumulonimbus
- A clear calm night: dew at midnight, fog by dawn
- The sealed jar warming and misting its cold lid