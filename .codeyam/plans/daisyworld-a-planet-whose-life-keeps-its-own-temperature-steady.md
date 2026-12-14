---
title: "Daisyworld: a planet whose life keeps its own temperature steady"
mode: ui
createdAt: "2026-12-14T13:58:47Z"
source: manual
---

## Summary

Watson & Lovelock's Daisyworld (1983) is the classic model of life regulating its own
planet. Black daisies absorb sunlight and warm the planet. White daisies reflect it
and cool it. As the star brightens over time, the mix of daisies shifts and the
planet's temperature stays almost flat until the daisies can cope no longer. It
connects ecology, albedo and radiation balance in a few equations a learner can
check. This plan adds a `daisyworld` module to `simbiguity-life`. Its radiation
balance uses the Stefan–Boltzmann law, so it matches `simbiguity-thermal`'s physics
without depending on it.

## Key Decisions

- **The original 1983 equations and parameters** (albedos 0.75/0.25/0.5, optimum
  22.5 °C, death rate 0.3, solar flux 917 W/m²), so results can be compared with the
  paper's figures.
- **Extensions as options**: more daisy colours, mutation, and a spatial version on
  the `spatial` grid later.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot`, with
  luminosity as an input; a game could drive a planet's climate from it.

## Implementation

### 1. Daisyworld module

**New file**: `crates/simbiguity-life/src/daisyworld.rs`

`Daisyworld::classic()`, `set_luminosity`, `step(dt)`, `planet_temperature_c()`,
`coverage()`, `sweep_luminosity(range) -> Vec<(L, T)>`. Export, capabilities, public
API, changelog.

### 2. Bridge and demo

**File**: `crates/simbiguity-life-wasm/src/lib.rs`

**File**: `site/demos/life/index.html`

A Daisyworld panel: a globe of black and white daisies, a slider for the star's
brightness, and the classic plot of temperature with and without life.

## Reused existing code

- `LotkaVolterra` stepping pattern from `crates/simbiguity-life/src/populations.rs`
- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `bare_planet_temperature` | 299.9 K | ±0.1 | required | (S·L·(1−A)/σ)^¼, L = 1, A = 0.5 |
| `growth_peaks_at_optimum` | 1.0 | ±1e-12 | required | β(22.5 °C) |
| `daisies_hold_temperature_steady` | ≤ 5 K | — | target | temperature spread while daisies survive |
| `no_daisies_outside_tolerance` | 0 | ≤ 1e-9 | required | coverage where β ≤ γ everywhere |

## Scenarios to Demonstrate

- A brightening star: black daisies first, then white, temperature flat
- The same star on a lifeless planet: temperature climbing steadily
- Collapse: the star too bright for any daisy