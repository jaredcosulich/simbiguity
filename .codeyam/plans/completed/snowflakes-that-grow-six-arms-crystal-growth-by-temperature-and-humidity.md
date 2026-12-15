---
title: "Snowflakes that grow six arms: crystal growth by temperature and humidity"
mode: ui
createdAt: "2026-12-14T13:59:10Z"
source: manual
---

## Summary

Every snowflake has six-fold symmetry because ice's crystal lattice is hexagonal, and
its shape records the temperature and humidity it grew through. Plates grow near
−2 °C, needles near −5 °C, and the classic branched dendrites near −15 °C in humid
air (the Nakaya diagram; Libbrecht 2005). `simbiguity-snow` makes snow settle and
melt but has no crystals. This plan adds a `crystal` module to `simbiguity-snow`:
Reiter's (2005) hexagonal cellular automaton and the Gravner–Griffeath (2009)
diffusion-limited model. A flake can grow along a path through changing conditions,
so a flake that fell through different layers of cloud shows it.

## Key Decisions

- **Hexagonal grid with exact 60° symmetry** when started symmetric (the update is
  written so floating-point order cannot break it).
- **Reiter for speed** (game-ready, thousands of distinct flakes), Gravner–Griffeath
  for realism and teaching.
- **Conditions → parameters** mapping cited to the Nakaya/Libbrecht morphology diagram.
- **Output** is a hex mask that the caller turns into a mesh or a texture (sparkle
  sprites in the winter demo).
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Crystal module

**New file**: `crates/simbiguity-snow/src/crystal.rs`

`Crystal::reiter(alpha, beta, gamma)`, `Crystal::gravner_griffeath(params)`,
`grow_step()`, `grow_through(path: &[(temp_c, supersaturation, steps)])`, `mask()`,
`habit()` (plate, column, needle, dendrite). Export from `crates/simbiguity-snow/src/lib.rs`;
capabilities; public API; changelog.

### 2. Bridge and demo

**File**: `crates/simbiguity-snow-wasm/src/lib.rs`

**File**: `site/demos/winter/index.html`

A "grow a snowflake" panel: drag a path through the Nakaya diagram and watch the
crystal change as it falls; falling flakes in the winter scene each a unique crystal.

## Reused existing code

- `simbiguity-snow` crate structure (`crates/simbiguity-snow/src/lib.rs`, `SnowError` in `crates/simbiguity-snow/src/error.rs`)
- `Rng` from `crates/simbiguity-core/src/rng.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `crystal_has_six_fold_symmetry` | 0 | 0 | required | state vs its 60° rotation, bit-exact |
| `reiter_low_beta_grows_dendrite` | 1 | — | target | habit() == Dendrite at β = 0.4, γ = 0.001 (Reiter 2005) |
| `reiter_high_beta_grows_plate` | 1 | — | target | habit() == Plate at β = 0.9 |
| `minus_15c_humid_is_dendritic` | 1 | — | target | habit() == Dendrite at −15 °C, humid (Nakaya) |
| `crystal_deterministic` | 0 | 0 | required |  |

## Scenarios to Demonstrate

- A stellar dendrite at −15 °C
- A hexagonal plate at −2 °C
- A flake that fell through two layers: plate centre with dendritic arms