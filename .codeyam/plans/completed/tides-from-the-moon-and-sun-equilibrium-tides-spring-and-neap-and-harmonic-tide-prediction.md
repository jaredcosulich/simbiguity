---
title: "Tides from the moon and sun: equilibrium tides, spring and neap, and harmonic tide prediction"
mode: ui
createdAt: "2026-12-14T13:58:45Z"
source: manual
---

## Summary

`simbiguity-sky` already knows where the moon and sun are for any date
(`moon_ecliptic` in `crates/simbiguity-sky/src/moon.rs`, `solar_position` in
`crates/simbiguity-sky/src/sun.rs`). Tides follow from those positions: the moon's
pull differs across the Earth's diameter, raising two bulges; the sun adds a bulge
about 0.46 times as large, so tides are biggest at new and full moon (**spring**) and
smallest at the quarters (**neap**). Real coasts follow **harmonic constituents**
(M2, S2, K1, O1 …) published for each port. This plan adds a `tides` module to
`simbiguity-sky`, so a coast in a game rises and falls at the right times.

## Key Decisions

- **Two levels**: the equilibrium tide from Newtonian tidal potential (teaches *why*),
  and harmonic prediction `h(t) = Z₀ + Σ fᵢHᵢcos(ωᵢt + V₀ᵢ + uᵢ − gᵢ)` with nodal
  corrections (Schureman 1958) for *real ports*. The caller supplies a port's
  amplitudes and phases; one example station's published NOAA constants are bundled
  as a cited fixture.
- **Output is a sea-level number** a caller passes to `simbiguity-waves` (mean sea
  level of the ocean) or to `simbiguity-rivers` (a tidal boundary).
- **Calculator, not stepped**: sky stays in `NOT_STEPPED`.
- **Usable alone or inside a game**: a pure function of time and place, cheap enough
  to call every frame.

## Implementation

### 1. Tides module

**New file**: `crates/simbiguity-sky/src/tides.rs`

`equilibrium_tide(when, place) -> f64` (metres), `TidalConstituent`, `PortTides`,
`predict(port, when)`, `next_high_low(port, when)`; constituent speeds from
astronomical arguments reused from `lunar_arguments`. Export in
`crates/simbiguity-sky/src/lib.rs`, list in `crates/simbiguity-sky/capabilities.toml`,
regenerate `api/simbiguity-sky.txt`, note in `CHANGELOG.md`.

### 2. Demo

**New file**: `site/demos/tides/index.html`

The earth–moon–sun diagram beside a harbour wall: scrub through a month and watch
spring and neap; a tide-table panel for the bundled station, with a plot of the
prediction. The bridge exports go in whichever bridge serves the night-sky demo
(`site/demos/night/`), or a new `simbiguity-sky-wasm` if that is cleaner.

## Reused existing code

- `moon_ecliptic`, `lunar_arguments`, `sun_ecliptic` from `crates/simbiguity-sky/src/moon.rs`
- `UtcDateTime`, `Place`, `solar_position` from `crates/simbiguity-sky/src/sun.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lunar_equilibrium_tide_amplitude` | 0.357 m | ±0.005 | required | (Mm/Me)(Re/d)³·Re at the sub-lunar point |
| `solar_to_lunar_tide_ratio` | 0.459 | ±0.01 | required | mean distances |
| `spring_neap_range_ratio` | 2.70 | ±0.05 | required | (1+0.459)/(1−0.459) |
| `spring_neap_period` | 14.765 days | ±0.01 | required | M2–S2 beat |
| `m2_period` | 12.4206 h | ±1e-4 | required | principal lunar semidiurnal |
| `station_prediction_matches_published` | 0 | ≤ 0.05 m RMS | target | bundled NOAA station, one month |

## Scenarios to Demonstrate

- A month of tides at the bundled station with springs at new and full moon
- The equilibrium bulges at the equator vs high latitude
- Diurnal vs semidiurnal coasts (K1/O1-dominated vs M2-dominated)