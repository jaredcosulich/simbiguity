---
title: "Reaction rates: ink that browns, paper that scorches, paint that fades"
mode: backend
createdAt: "2026-12-06T15:34:46Z"
source: manual
---

## Summary

Many of the most telling changes in an old house are chemistry over time: invisible ink that browns when the paper is warmed, paper that scorches if held too long, paint that fades in sunlight, a radium dial that glows less each decade, a candle burning down. simbiguity has no model of reaction rates. This plan adds `simbiguity-chemistry`, a small engine for how fast things change: first-order kinetics and half-lives, Arrhenius temperature dependence, light-dose (photochemical) fading, and threshold "visible change" measures, with real cited parameters for a handful of house-scale reactions. It is coupled to other engines the simbiguity way, by the caller passing numbers: the heat engine supplies a temperature, the renderer or sky supplies a light dose, and this engine returns how far a reaction has gone.

## Key Decisions

- **An engine crate, layer 3.** It depends only on `simbiguity-math`, `simbiguity-core` and foundation data. It never imports the heat engine; a caller passes temperatures in.
- **Extent of reaction as the state.** Each reaction tracks a progress value from 0 to 1 per object (or per small patch of a surface, for ink and scorch marks), stepped on the fixed clock, so a half-browned letter stays half-browned through saves and replays.
- **Three rate laws, each textbook:**
  - first order with a rate constant or half-life (radioactive decay, slow ageing)
  - Arrhenius, k = A·exp(−Eₐ/RT) (browning, scorching, wax and oil softening)
  - photochemical dose, where fading depends on the light received (lux·hours) under reciprocity (Bunsen–Roscoe), with the Blue Wool standard scale as a reference
- **Visible change is a named threshold.** "The ink is readable" or "the paper is scorched" is a progress level with a source or a documented assumption, so a game asks the engine rather than inventing its own cut-off.
- **A small starter set of reactions with sources:** sugar-and-acid ink (lemon or onion juice) browning, cellulose (paper) scorching, lead-white and vermilion darkening, an organic lake fading in light, and radium-226 decay. Each entry names its source and states whether its parameters are measured or fitted.
- **No combustion here.** Burning is heat release plus fluids plus this engine's rates; the flames plan builds it.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-chemistry/src/lib.rs`
**New file**: `crates/simbiguity-chemistry/src/rates.rs`

`#![no_std]` + `alloc`, a `ChemistryError` enum, rate laws as pure functions, and a `Reactions` simulation (implements `Simulation` and `Snapshot`) that steps many progress values given their temperatures and light doses.

### 2. Reaction data

**New file**: `crates/simbiguity-chemistry/src/catalog.rs`

The starter reactions with sources, units in every doc comment, and their visible-change thresholds.

### 3. Model card, umbrella feature and demo

A `capabilities.toml` (assumptions: well-mixed, no diffusion, constant composition), an umbrella feature `chemistry`, a layer-table entry if the architecture plan has landed, and a demo: a letter warmed over a lamp with temperature and ink and paper progress plotted, plus a painting fading under a window over a simulated century.

## Reused existing code

- `exp` and `ln` in `crates/simbiguity-math/src/float.rs`
- `Simulation`, `Snapshot` and `Seconds` in `crates/simbiguity-core/src/simulation.rs`
- `simbiguity-plot` for the demo's curves

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `radium_halves_in_sixteen_hundred_years` | 0.5 | ±1e-9 | required | half-life 1600 y |
| `arrhenius_ten_degrees_nearly_doubles_the_rate` | 1.967 | ±0.005 | required | Eₐ = 50 kJ/mol, 20 → 30 °C |
| `same_light_dose_same_fading` | 0 | ±1e-12 | required | reciprocity: 100 lx for 10 h equals 1000 lx for 1 h |
| `ink_browns_before_paper_scorches` | ≥ 2 | — | target | ratio of time to scorch over time to readable ink, letter held 5 cm from a hot bulb |
| `progress_never_exceeds_one` | 0 | exact | required | randomized inputs |
| `chemistry_snapshot_replay_is_bit_identical` | 0 differing bits | exact | required | |

## Scenarios to Demonstrate

- A blank letter held near a lamp: the ink appears, then the paper starts to brown if held too long
- A painting by a sunny window over 100 simulated years, its red lake fading first
- A radium dial's activity across a century