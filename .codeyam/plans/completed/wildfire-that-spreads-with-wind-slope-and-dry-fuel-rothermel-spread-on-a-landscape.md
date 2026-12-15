---
title: "Wildfire that spreads with wind, slope and dry fuel: Rothermel spread on a landscape"
mode: ui
createdAt: "2026-12-14T13:59:10Z"
source: manual
dependsOn: ["wind-field-wind-that-varies-across-a-landscape-slows-near-the-ground-gusts-and-speeds-up-over-hills"]
---

## Summary

A wildfire is where several existing engines meet: wind pushes the flames, slope
preheats the fuel uphill, fuel moisture from the weather slows or stops the fire, and
vegetation is the fuel. Fire science gives a standard model for it: **Rothermel's
(1972) surface spread equation**, used in BehavePlus and FARSITE, with an elliptical
fire shape whose length-to-breadth ratio grows with wind (Anderson 1983). This plan
adds a new engine, **`simbiguity-wildfire`**. Fire spreads over a fuel map by minimum
travel time (Finney 2002), with fireline intensity and flame length from Byram's
equations. A game or lesson can light a fire, cut a firebreak and watch the front
move.

## Key Decisions

- **Rothermel spread rate** with the standard fuel models (Anderson 1982's 13; Scott &
  Burgan 2005's 40 as data), wind factor φw and slope factor φs; reference spread rates
  pinned against published BehavePlus tables at execution.
- **Minimum-travel-time spread** on the grid with elliptical expansion, so fire shapes
  are right rather than diamond-shaped.
- **All drivers are inputs**: wind per cell (from `simbiguity-wind` via the caller),
  slope and aspect (from any heightfield), dead fuel moisture (from weather/moisture),
  fuel model per cell (from vegetation). Outputs a caller can pass on: heat release
  for `simbiguity-thermal`, smoke source for `simbiguity-fluids`, burned cells for the
  forest model.
- **Interventions**: ignite, firebreak (fuel removed), water drop (moisture raised).
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-wildfire/src/lib.rs`

Modules `rothermel.rs` (`spread_rate`, `FuelModel` table), `ellipse.rs`, `mtt.rs`
(minimum travel time), `byram.rs` (`fireline_intensity`, `flame_length`), `error.rs`.
`Wildfire::new(grid, fuel, seed)`, `set_wind`, `set_moisture`, `ignite(x, z)`,
`step(dt)`, `burn_state_at(x, z)`, `front()`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-wildfire` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `wildfire` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-wildfire/capabilities.toml` (new);
`api/simbiguity-wildfire.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-wildfire-wasm/src/lib.rs`

**New file**: `site/demos/wildfire/index.html`

A hillside of grass, shrub and timber from the terrain presets; click to ignite; wind
from the wind engine; draw firebreaks; readouts of spread rate, intensity and flame
length.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `Heightfield` from `crates/simbiguity-terrain/src/state.rs` (demo slope source, passed as a slice)
- The wind field's point query from the wind plan (this plan's `dependsOn`), used only in the demo's coupling code

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `byram_fireline_intensity` | 900 kW/m | ±1e-9 | required | H = 18000 kJ/kg, w = 0.5 kg/m², R = 0.1 m/s |
| `byram_flame_length` | 1.771 m | ±0.005 | required | 0.0775·I^0.46, I = 900 kW/m |
| `no_wind_flat_fire_is_circular` | 1.0 | ±0.05 | required | length-to-breadth ratio |
| `fire_stops_at_moisture_of_extinction` | 0 | 0 | required | spread rate at dead fuel moisture ≥ M_x |
| `fire_runs_faster_uphill` | > 1.0 | — | required | uphill ÷ downhill spread |
| `fuel_model_1_spread_matches_behaveplus` | 1.0 | ±5% | target | spread rate ÷ BehavePlus value, pinned at execution |
| `wildfire_512x512_step` | ≤ 4 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A grass fire on flat ground with no wind: a growing circle
- The same fire in wind: a long ellipse
- A fire racing uphill and slowing on the far side
- A firebreak holding, and one the wind carries the fire across