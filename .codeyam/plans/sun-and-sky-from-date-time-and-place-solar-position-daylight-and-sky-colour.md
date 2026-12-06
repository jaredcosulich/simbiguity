---
title: "Sun and sky from date, time and place: solar position, daylight and sky colour"
mode: ui
createdAt: "2026-12-06T13:20:54Z"
source: manual
dependsOn: ["physically-based-materials-and-lights-in-real-units"]
---

## Summary

Daylight is the main light in any realistic house, and today simbiguity has no sun, only a fixed light direction. The physically-based lights plan adds a `Sun { direction, lux }` light, but nothing says where the sun is or how bright and what colour daylight is. This plan adds a small simulation crate that computes the sun's position from date, time and place, its brightness after passing through the atmosphere, and the colour of the clear sky. Rooms can then be lit by the real sun for a real place and time: low gold light through a west window on a winter evening, short noon shadows in summer. It also teaches seasons, latitude and why sunsets are red, each checked against textbook answers.

## Key Decisions

- **A new simulation crate, `simbiguity-sky`.** Solar position and atmospheric light are physics, not rendering. Per the one-concern-per-crate rule, the renderer consumes its output (direction, illuminance, sky colour) and never the reverse. It depends only on `simbiguity-math`.
- **NOAA solar position algorithm.** Its accuracy (about 0.01° for the years that matter) is far beyond what a scene needs, and it is well documented and easy to check by hand. The VSOP87-level methods are overkill.
- **Kasten–Young air mass for sunlight.** Direct sun illuminance falls with the path length through air. Kasten–Young is a standard, compact formula that stays sensible near the horizon.
- **Preetham analytic sky model for sky colour.** It is a handful of formulas with a turbidity parameter, small enough to write and test from scratch. Hosek–Wilkie is more accurate but ships large data tables. Swap later if needed.
- **Depends on the physically-based lights plan**, which defines the `Sun { direction, lux }` light this crate drives.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-sky/src/lib.rs`

`#![no_std]` + `alloc`, a `SkyError` enum, and module docs explaining declination, hour angle and the equation of time.

### 2. Solar position

**New file**: `crates/simbiguity-sky/src/sun.rs`

From a UTC date-time, latitude and longitude, return elevation and azimuth, plus sunrise, solar noon and sunset times. Uses `sin`, `cos`, `asin`, `acos` and `atan2` from `simbiguity-math`.

### 3. Sunlight through the atmosphere

**New file**: `crates/simbiguity-sky/src/atmosphere.rs`

Air mass from elevation, direct-beam illuminance in lux, and sun colour (reddening at low elevation), with turbidity as the haze control.

### 4. Sky colour

**New file**: `crates/simbiguity-sky/src/preetham.rs`

Sky radiance and colour for any view direction, given the sun's position and turbidity. Also provide a low-resolution sky environment the renderer can sample for ambient light.

### 5. Wire it to the renderer and a demo

**File**: `crates/simbiguity-render/src/scene.rs`

Add a way to set the scene's sun light and sky background from `simbiguity-sky` output, without the render crate depending on it: the bridge or demo passes the plain numbers through. Add a demo with a place and time-of-day slider, and a capabilities manifest for the new crate.

### 6. Register the new crate in the architecture

**File**: `crates/simbiguity/Cargo.toml`

- `simbiguity-sky` is an engine (layer 3: may depend only on `simbiguity-math`, `simbiguity-core` and foundation data such as `simbiguity-materials`, never on another engine or on rendering; it shares results with other engines as plain numbers passed by the caller). Add an umbrella feature `sky` (with its `std` pass-through) and a re-export in `crates/simbiguity/src/lib.rs`, and give it a `capabilities.toml`.

If the architecture plan (`architecture-that-stays-modular-documented-crate-layers-enforced-by-a-test`) has already landed, also add each crate to the layer table in `xtask/src/architecture_tests.rs` and to the diagram in `ARCHITECTURE.md`; the layering test fails until you do. If it hasn't landed yet, that plan registers the crate when it runs.

If the world builder (`simbiguity-world`) has landed, also add this engine's world adapter behind a feature, following the adapter guide in that crate's docs, so worlds built from material descriptions drive it automatically. If it hasn't landed, the world builder plan leaves the slot ready.

## Reused existing code

- `sin_cos`, `asin`, `acos`, `atan2` and `exp` in `crates/simbiguity-math/src/float.rs`
- `Light` in `crates/simbiguity-render/src/scene.rs` (today's fixed light, which the sun replaces)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `equinox_noon_on_the_equator_is_overhead` | 90° | ±0.5° | required | declination ≈ 0 at the March equinox |
| `london_june_solstice_noon_elevation` | 61.94° | ±0.1° | required | 90 − 51.5 + 23.44 |
| `london_december_solstice_noon_elevation` | 15.06° | ±0.1° | required | 90 − 51.5 − 23.44 |
| `london_june_solstice_day_length` | 16.40 h | ±0.05 h | required | geometric: cos H = −tan φ · tan δ, no refraction |
| `sun_rises_in_the_east_at_the_equinox` | 90° azimuth | ±1° | required | |
| `air_mass_at_zenith_is_one` | 1.0 | ±1e-3 | required | Kasten–Young |

## Tests

Checks with no single number to pin, alongside the Acceptance Values above:

- `noaa_reference_case_matches`: one published NOAA worked example (place, date, time) reproduces its elevation and azimuth to within 0.05°. Pick the example at build time and record its source in the test description.
- `low_sun_is_dimmer_and_redder`: as elevation drops, direct illuminance falls and the red-to-blue ratio of sunlight rises.
- `clear_sky_zenith_is_bluer_than_horizon`: in the Preetham model at turbidity 3, the zenith is bluer than the horizon (target, not required).

## Scenarios to Demonstrate

- One room at 9 am, noon and 6 pm on the same day
- The same window in June and December at the same latitude
- Low winter sun across a floor, with long shadows (once soft shadows land)
- A hazy afternoon versus a clear one, by turbidity