---
title: "Falling leaves and spinning seeds: flutter, tumble and the maple samara's helicopter descent"
mode: ui
createdAt: "2026-12-14T13:58:46Z"
source: manual
---

## Summary

A falling leaf doesn't drop straight down. It flutters side to side or tumbles end
over end, and which one depends on its shape and weight. A maple seed (samara)
autorotates like a helicopter rotor and falls slowly enough for the wind to carry it
far. This plan adds a `fall` module to `simbiguity-plants`: the quasi-steady
falling-plate model of Andersen, Pesavento & Wang (2005) for leaves, an autorotation
model for samaras, and simple seed-dispersal kernels. A game gets autumn leaves that
fall believably and seeds that spread trees downwind.

## Key Decisions

- **2.5D rigid plate with quasi-steady lift, drag and rotational lift** (APW 2005) for
  leaves; the flutter-or-tumble regime follows from the plate's thickness-to-width
  ratio and density, checked against their phase diagram.
- **Samara by blade-element momentum**: descent speed from disc loading, plus the
  measured stable coning angle, with cited measurements (Norberg 1973; Azuma &
  Yasuda 1989).
- **Wind is a closure** `wind_at(Vec3) -> Vec3`, the same seam `GrassField::step_with`
  uses, so the wind engine or a constant drives it.
- **Dispersal kernel** (ballistic: distance ≈ H·U/v_t) for whole-tree seed rain,
  feeding `forest` recruitment through the caller.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Fall module

**New file**: `crates/simbiguity-plants/src/fall.rs`

`FallingPlate::leaf(species, seed)`, `Samara::maple()`, `step(dt, wind_at)`,
`transform()`; `terminal_velocity_broadside`, `samara_descent_speed`,
`ballistic_dispersal_distance`. Export, list in `crates/simbiguity-plants/capabilities.toml`,
regenerate `api/simbiguity-plants.txt`, note in `CHANGELOG.md`.

### 2. Bridge and demo

**File**: `crates/simbiguity-plants-wasm/src/lib.rs`

Exports for a batch of falling leaves and samaras as an instance buffer.

**File**: `site/demos/garden/index.html`

An autumn scene in the garden demo: leaves fluttering and tumbling from the tree,
samaras spinning down; a panel dropping one leaf at a time with its trajectory drawn.

## Reused existing code

- `GrassField::step_with` closure pattern from `crates/simbiguity-plants/src/grass.rs`
- `Leaf` from `crates/simbiguity-plants/src/types.rs`
- `Vec3`, `Quat` from `crates/simbiguity-math`
- `Rng` from `crates/simbiguity-core/src/rng.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `broadside_terminal_velocity` | 1.827 m/s | ±0.005 | required | m = 1.5 g, A = 0.006 m², Cd = 1.2, ρ = 1.225 |
| `thick_plate_tumbles_thin_plate_flutters` | 1 | — | required | regimes either side of the APW boundary |
| `maple_samara_descent_speed` | 1.0 m/s | ±0.3 | target | measured Acer samaras |
| `ballistic_dispersal_distance` | 100 m | ±1e-9 | required | H = 20 m, U = 5 m/s, v_t = 1 m/s |
| `leaves_drift_downwind` | > 0 | — | required | mean landing offset · wind direction |
| `thousand_leaves_step` | ≤ 1 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A still day: leaves fluttering down beneath the tree
- A windy day: leaves streaming away downwind
- A heavy leaf tumbling vs a light one fluttering
- A maple dropping samaras that spin away across a field