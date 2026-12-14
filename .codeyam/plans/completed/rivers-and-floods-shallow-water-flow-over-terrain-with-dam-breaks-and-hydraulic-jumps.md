---
title: "Rivers and floods: shallow-water flow over terrain with dam breaks and hydraulic jumps"
mode: ui
createdAt: "2026-12-14T13:58:45Z"
source: manual
---

## Summary

`simbiguity-terrain` routes water to carve valleys (flow accumulation, and the
virtual-pipe storm model `PipeState` in `crates/simbiguity-terrain/src/pipe.rs`), and
`simbiguity-fluids` pours water in a box. Neither gives a river you can watch flow:
water that speeds up through a narrows, floods a plain when a dam fails, forms a
standing hydraulic jump below a weir, and fills a lake to its spill point. This plan
adds a new engine, **`simbiguity-rivers`**: the 2D **shallow-water equations** solved
by a well-balanced finite-volume scheme with wetting and drying, on any heightfield,
checked against the classic analytic answers (Ritter's dam break, the hydraulic-jump
depth ratio, Manning's uniform flow).

## Key Decisions

- **Finite volume, HLL fluxes with hydrostatic reconstruction** (Audusse et al. 2004):
  conserves water exactly, keeps a lake perfectly still over a bumpy bed, and handles
  shocks (bores, jumps) without oscillating. A CFL-limited substep inside the fixed
  outer step keeps `step(dt)` deterministic.
- **Friction by Manning's n** per cell (cited table: concrete, gravel bed, floodplain
  grass, forest).
- **Bed is caller data**: a plain height slice, so a game can use its own terrain;
  sources (springs, rain from `simbiguity-weather`) and sinks are inputs.
- **Separate from terrain's pipe model**, which stays the cheap erosion driver; a
  later plan can let terrain consume this engine's velocities through the caller.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-rivers/src/lib.rs`

`RiverField::new(bed, cell_size, manning_n)`, `add_source`, `set_rain`, `step(dt)`,
`depth_at(x, z)`, `velocity_at(x, z)`, `froude_at`, `breach(cells)` for dam breaks.
Modules `hll.rs`, `reconstruct.rs`, `friction.rs`, `wetdry.rs`, `error.rs`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-rivers` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `rivers` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-rivers/capabilities.toml` (new);
`api/simbiguity-rivers.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-rivers-wasm/src/lib.rs`

**New file**: `site/demos/rivers/index.html`

A river through an eroded valley from the terrain demo's presets, with flow arrows
and a Froude-number overlay; buttons to break a dam, raise rain, and drop a weir that
forms a hydraulic jump.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `Heightfield` from `crates/simbiguity-terrain/src/state.rs` (demo source of beds, passed as a slice)
- `priority_flood` from `crates/simbiguity-terrain/src/flow.rs` (demo: initial lake levels)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `dam_break_front_speed` | 6.264 m/s | ±3% | required | Ritter: 2√(g·h₀), h₀ = 1 m, dry bed |
| `hydraulic_jump_depth_ratio` | 3.772 | ±3% | required | ½(√(1+8Fr²)−1), Fr₁ = 3 |
| `manning_uniform_velocity` | 1.054 m/s | ±2% | required | n = 0.03, R = 1 m, S = 0.001 |
| `lake_at_rest_stays_still` | 0 | ≤ 1e-12 m/s | required | bumpy bed, well-balanced |
| `water_volume_conserved` | 0 | ≤ 1e-12 relative | required | closed basin |
| `river_256x256_step` | ≤ 4 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A steady river through a valley, fast in the narrows and slow in the pools
- A dam break flooding a plain
- A hydraulic jump below a weir
- Heavy rain filling a basin until it spills