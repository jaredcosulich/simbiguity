---
title: "Flames: candles, oil lamps and fires as sources of heat, light and smoke"
mode: backend
createdAt: "2026-12-06T15:35:00Z"
source: manual
dependsOn: ["reaction-rates-ink-that-browns-paper-that-scorches-paint-that-fades", "colour-science-spectra-historical-pigments-paint-mixing-and-metamerism", "heat-engine-conduction-cooling-and-radiation-as-thermal-networks", "fluids-engine-smoke-steam-and-air-currents-with-stable-fluids"]
---

## Summary

Before electricity, every room in an old house was lit and warmed by flame: candles, oil lamps, gas mantles, fireplaces. A flame is several physical systems at once. It releases heat, gives light whose colour follows its temperature, burns fuel at a rate set by that heat, flickers when air moves, and makes smoke and hot air that rise. simbiguity is gaining the parts (heat, fluids, reaction rates, colour) but has nothing that ties them into a flame. This plan adds flames as coupled sources: a small flame model that, given fuel and air, produces heat output, luminous flux and colour temperature, fuel burn rate, smoke and buoyant plume inputs for the fluids engine, and a flicker driven by the air around it, all checked against measured candles and lamps.

## Key Decisions

- **A flame is a source description plus a little state**, not a combustion CFD simulation. Heat release from the fuel's heat of combustion and burn rate; light from published luminous efficacies; colour from the measured flame temperature via `simbiguity-colour`'s blackbody. That is what a room needs.
- **Lives in `simbiguity-chemistry`** as a `flames` module, because burning is a reaction rate; it hands heat to the heat engine, a plume to the fluids engine and light to the renderer as plain numbers passed by the caller, keeping the engines independent.
- **Flicker from physics.** A candle's flame oscillates near 10 Hz on its own (a buoyant-flow instability) and bends and gutters in a draught. The flicker model takes the local air velocity from the fluids engine and a seeded jitter, and outputs luminous flux and position over time. No artistic noise curve.
- **Fuels with sources:** paraffin wax, beeswax, tallow, paraffin (kerosene) lamp oil, coal gas, oak and coal for a hearth.
- **Burn-down state.** A candle shortens and a lamp's reservoir empties, so time passing in the game is visible and measurable (a candle as a clock).

## Implementation

### 1. Flame model

**New file**: `crates/simbiguity-chemistry/src/flames.rs`

Fuel table with heat of combustion, burn rate, flame temperature and luminous efficacy; the flame state (fuel remaining, wick length) and its step; plume, heat and light outputs.

### 2. Flicker

**New file**: `crates/simbiguity-chemistry/src/flicker.rs`

The buoyant oscillation and draught response, driven by an air velocity input and a seeded `Rng`.

### 3. Demo and model card

A candle and an oil lamp on a table in a room with a door that can be opened: flux, heat output, fuel left and flicker plotted, and the flame bending when the draught arrives. Capabilities entries state the assumptions (laminar diffusion flames, measured efficacies, no soot radiation detail).

## Reused existing code

- The reaction-rate engine from the reaction-rates plan (`simbiguity-chemistry`)
- Blackbody colour from the colour-science plan
- `Rng` in `crates/simbiguity-core/src/rng.rs`
- The heat engine's sources and the fluids engine's buoyancy inputs, both fed by the caller

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `eighty_watt_candle_burns_its_wax` | 6.86 g/h | ±1% | required | 80 W, paraffin 42 MJ/kg |
| `candle_flicker_frequency` | 10 Hz | ±2 Hz | target | still air, published measurement |
| `candle_luminous_flux` | 12.6 lm | ±3 | target | about one candela, isotropic |
| `candle_flame_colour_temperature` | 1900 K | ±100 K | target | |
| `flame_bends_downwind` | ≥ 10° | — | target | 0.5 m/s draught |
| `flames_replay_bit_identical` | 0 differing bits | exact | required | |

## Scenarios to Demonstrate

- A candle burning down over an accelerated evening
- A door opening and the candle flame bending and guttering
- An oil lamp turned up and down: brighter, hotter, burning faster