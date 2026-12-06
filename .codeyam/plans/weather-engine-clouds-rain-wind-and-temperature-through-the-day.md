---
title: "Weather engine: clouds, rain, wind and temperature through the day"
mode: ui
createdAt: "2026-12-06T13:28:09Z"
source: manual
dependsOn: ["sun-and-sky-from-date-time-and-place-solar-position-daylight-and-sky-colour"]
---

## Summary

A house feels real when the world outside it changes: clouds dim the afternoon, rain streaks the windows, wind gusts sway the curtains and the evening turns cold. The sky plan gives a clear sky only. This plan adds `simbiguity-weather`, a small deterministic engine for outdoor conditions (cloud cover, rain rate, wind and gusts, air temperature and humidity) that changes plausibly over a day from a seed. Its outputs are plain numbers that other engines and the renderer use: the sky dims under cloud, the heat engine sees the outdoor temperature, cloth and smoke feel the wind. Rain on glass and wet surfaces are rendered. Each relationship is checked against a textbook or empirical formula.

## Key Decisions

- **A separate engine crate with no dependencies on other engines.** Weather produces numbers; the code that uses them passes them to sky, thermal, cloth and fluids. That keeps the architecture plan's rule that engines never depend on each other.
- **Seeded and scriptable.** Conditions evolve from a seed with smooth noise (so a replay is bit-identical), and a game can also script exact weather ("storm at 9 pm") for a puzzle.
- **Empirical formulas with sources.** Cloud dimming uses Kasten–Czeplak, the dew point uses the Magnus formula, and raindrop speed uses Gunn–Kinzer data. Each is cited in its doc comment.
- **Rendering stays in the renderer.** Rain streaks on glass and wet-surface darkening are render features driven by a rain-rate number, not code in the weather crate.
- **Depends on the sky plan**, whose sky and sun illuminance the cloud cover scales.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-weather/src/lib.rs`

`#![no_std]` + `alloc`, a `WeatherError` enum, a `Weather` state (cloud cover 0–1, rain mm/h, wind vector and gust, temperature, relative humidity), and `Simulation` from `simbiguity-core`.

### 2. Evolution over time

**New file**: `crates/simbiguity-weather/src/evolve.rs`

Smooth seeded noise for each quantity, with physically sensible links (rain needs cloud; temperature follows the sun with a lag and drops under cloud), plus a scripted mode.

### 3. Derived quantities

**New file**: `crates/simbiguity-weather/src/derived.rs`

Cloud dimming of global illuminance, dew point, wind chill and raindrop fall speed.

### 4. Rain and wet surfaces in the renderer

**File**: `crates/simbiguity-render/src/scene.rs`

A rain-rate input that drives a streaks-on-glass material and darkening plus higher gloss on outdoor surfaces.

### 5. Capabilities, umbrella and demo

**New file**: `crates/simbiguity-weather/capabilities.toml`

A window demo over a seeded day: sun, cloud, rain and wind, with the curtain and the room's temperature responding.

### 6. Register the new crate in the architecture

**File**: `crates/simbiguity/Cargo.toml`

- `simbiguity-weather` is an engine (layer 3: may depend only on `simbiguity-math`, `simbiguity-core` and foundation data such as `simbiguity-materials`, never on another engine or on rendering; it shares results with other engines as plain numbers passed by the caller). Add an umbrella feature `weather` (with its `std` pass-through) and a re-export in `crates/simbiguity/src/lib.rs`, and give it a `capabilities.toml`.

If the architecture plan (`architecture-that-stays-modular-documented-crate-layers-enforced-by-a-test`) has already landed, also add each crate to the layer table in `xtask/src/architecture_tests.rs` and to the diagram in `ARCHITECTURE.md`; the layering test fails until you do. If it hasn't landed yet, that plan registers the crate when it runs.

If the world builder (`simbiguity-world`) has landed, also add this engine's world adapter behind a feature, following the adapter guide in that crate's docs, so worlds built from material descriptions drive it automatically. If it hasn't landed, the world builder plan leaves the slot ready.

## Reused existing code

- `Rng` in `crates/simbiguity-core/src/rng.rs`
- `exp` and `ln` in `crates/simbiguity-math/src/float.rs`
- `Scene` in `crates/simbiguity-render/src/scene.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `overcast_sky_lets_through_a_quarter` | 0.25 | ±1e-6 | required | Kasten–Czeplak: 1 − 0.75·N^3.4 at N = 1 |
| `dew_point_at_twenty_degrees_half_humidity` | 9.26 °C | ±0.05 | required | Magnus formula, 20 °C and 50% RH |
| `two_millimetre_raindrop_falls_at` | 6.49 m/s | ±3% | required | Gunn–Kinzer measurement |
| `clear_sky_is_not_dimmed` | 1.0 | ±1e-9 | required | N = 0 |
| `weather_day_replay_is_bit_identical` | 0 differing bits | exact | required | determinism from one seed |

## Tests

- `no_rain_without_cloud`: across many seeded days, rain never falls when cloud cover is below the rain threshold.
- `scripted_storm_arrives_on_time`: a scripted storm at a given time produces its rain rate at that time.

## Scenarios to Demonstrate

- One seeded day at a window: a bright morning, a cloudy afternoon, evening rain
- The same moment, clear versus overcast, side by side
- Rain streaking a window while the curtain moves in the gusts