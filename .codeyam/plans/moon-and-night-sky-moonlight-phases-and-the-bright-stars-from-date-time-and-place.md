---
title: "Moon and night sky: moonlight, phases and the bright stars from date, time and place"
mode: backend
createdAt: "2026-12-06T15:34:56Z"
source: manual
dependsOn: ["sun-and-sky-from-date-time-and-place-solar-position-daylight-and-sky-colour"]
---

## Summary

Night is when a house is most mysterious, and simbiguity can light a scene only by the sun. The sun-and-sky plan computes where the sun is, how bright daylight is and the colour of a clear sky, but nothing about the moon or the stars. This plan extends `simbiguity-sky` with the moon (position, phase, brightness of moonlight on the ground), the brightest stars (positions and colours) and the faint glow of a moonless sky, all from a date, a time and a place. A game can then light a room at 2 a.m. honestly: moonlight only where the moon actually is, about 0.2 lux under a full moon, colourless to the eye, and nothing at all through a window that faces away from it. The House of Ambiguity opens on such a night, in a painter's north-facing room.

## Key Decisions

- **Extend `simbiguity-sky`, don't start a new crate.** The moon and stars use the same time scales, coordinate transforms (equatorial to horizontal) and atmospheric extinction as the sun. One crate, one set of conventions.
- **Moon position from Meeus's truncated lunar theory** (*Astronomical Algorithms*, chapter 47): the main periodic terms give about 10″ in longitude, which is far better than a scene needs, and it is checkable by hand against the book's worked example.
- **Phase and illuminated fraction from the Sun–Moon–Earth angle** (Meeus chapter 48), and the bright limb's position angle so the renderer draws the crescent the right way round.
- **Moonlight on the ground from the Krisciunas–Schaefer (1991) model**: the Moon's magnitude from phase angle, extinction through air mass (the same Kasten–Young air mass the sun uses), converted to lux on a horizontal surface and on a surface facing the moon.
- **A small bright-star catalog as data**: about 300 stars to visual magnitude 4.0, with J2000 positions, magnitude and B–V colour index from the Yale Bright Star Catalogue (public domain). Precession to the date of the scene. Colour temperature from B–V by Ballesteros's (2012) formula. A sky this sparse is what the eye sees from a lit town; more stars can come later.
- **Night-sky glow as one number with a source:** illuminance from airglow and starlight on a moonless clear night (about 0.001 lux), so a moonless night is dark but not black.
- **Outputs are plain numbers.** Direction, illuminance and colour temperature for the moon; a star list for a sky dome. The renderer and games consume them; the sky crate never depends on rendering.

## Implementation

### 1. Moon position and phase

**New file**: `crates/simbiguity-sky/src/moon.rs`

Geocentric ecliptic longitude, latitude and distance from a UTC date-time (Meeus 47); topocentric correction (parallax is up to about 1°, which matters near the horizon); altitude and azimuth for a place; moonrise and moonset; illuminated fraction, phase angle and bright-limb angle (Meeus 48).

### 2. Moonlight and night-sky glow

**New file**: `crates/simbiguity-sky/src/night.rs`

Krisciunas–Schaefer moon brightness and extinction, moonlight illuminance in lux, and night-sky background illuminance. Exposed as a `NightSky` record the renderer can turn into a `LightSource::Sun`-style directional light plus ambient.

### 3. Bright stars

**New file**: `crates/simbiguity-sky/src/stars.rs`
**New file**: `crates/simbiguity-sky/data/bright-stars.txt`

The catalog as compact text (checked in, with its source and licence), precession to date, horizontal coordinates, and colour temperature from B–V.

### 4. Model card and demo

The `simbiguity-sky` capabilities manifest gains the moon, night-sky and star capabilities, with assumptions (truncated lunar theory, clear sky, no light pollution model), valid range (years 1800–2200) and references. The sky demo gains a night mode: scrub the hours and watch the moon rise, wax and set over a horizon, with the moonlight lux readout.

## Reused existing code

- `sin`, `cos`, `asin`, `atan2` in `crates/simbiguity-math/src/float.rs`
- The `Seconds` type in `crates/simbiguity-core/src/simulation.rs`
- The time scales, air mass and coordinate transforms that the sun-and-sky plan adds to `simbiguity-sky` (this plan extends that crate, so it runs after it)
- `LightSource::Sun` in `crates/simbiguity-render/src/scene.rs` as the light the renderer builds from the moon's direction and lux

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `moon_longitude_matches_meeus_example_47a` | 133.162655° | ±0.001° | required | 1992 April 12, 0h TD |
| `moon_distance_matches_meeus_example_47a` | 368409.7 km | ±1 km | required | same date |
| `moon_illuminated_fraction_matches_meeus_example_48a` | 0.6786 | ±0.001 | required | same date |
| `sun_colour_temperature_from_b_minus_v` | 5778 K | ±50 K | required | B–V = 0.65, Ballesteros 2012 |
| `full_moon_high_in_the_sky_gives_about_a_fifth_of_a_lux` | 0.2 lx | ±0.1 | target | full moon at 60° altitude, clear sky |
| `moon_below_horizon_gives_no_moonlight` | 0 lx | exact | required | |
| `moonless_clear_night_glow` | 0.001 lx | ±0.0005 | target | airglow plus starlight |

Also test the Moon's and a bright star's altitude against a published almanac for a date chosen at build time (within 0.1°).

## Scenarios to Demonstrate

- A full moon rising in the east-south-east and its moonlight lux climbing as it gains height
- A thin crescent low in the west after sunset, bright limb facing the set sun
- A moonless night: only starlight and sky glow
- The same night seen from latitude 54° N and from the equator