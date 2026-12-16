---
title: "Lava flows that slow and freeze: a cooling Bingham gravity current over terrain"
mode: ui
createdAt: "2026-12-14T13:58:48Z"
source: manual
---

## Summary

Lava is a fluid that thickens as it cools and only moves when pushed hard enough: a
**Bingham** fluid with a yield stress. A flow stops when it becomes thinner than a
critical depth, forms levées along its edges, grows a crust as it radiates heat, and
glows from yellow to dull red as it cools. This plan adds a new engine,
**`simbiguity-lava`**: depth-averaged viscous flow over a heightfield (Jeffreys
velocity profile) with a yield stress, temperature-dependent viscosity and radiative
and conductive cooling. A game gets an eruption that buries a valley at a believable
pace and glows the right colour.

## Key Decisions

- **Depth-averaged, inertia-free** (lava is far too viscous for inertia to matter):
  flux from the Bingham/Jeffreys relation, explicit with adaptive substeps.
- **Cooling** by radiation (εσT⁴) and conduction to the ground; viscosity rises with
  falling temperature (Giordano et al. 2008-style fit, cited), yield stress grows with
  crystallinity.
- **Temperature is an output** so the caller can colour it with `simbiguity-colour`'s
  black-body spectrum and heat neighbours with `simbiguity-thermal`.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-lava/src/lib.rs`

`LavaFlow::new(bed, cell_size, lava: LavaKind)` (basalt, andesite presets),
`set_vent(x, z, effusion_rate, temp)`, `step(dt)`, `thickness_at`, `temperature_at`,
`crust_at`. Modules `bingham.rs`, `cooling.rs`, `rheology.rs`, `error.rs`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-lava` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `lava` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-lava/capabilities.toml` (new);
`api/simbiguity-lava.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-lava-wasm/src/lib.rs`

**New file**: `site/demos/lava/index.html`

A volcano flank from the terrain presets: open a vent, watch the flow channel and
levée, cool from yellow to black; compare basalt and andesite runout.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- Black-body spectrum from `crates/simbiguity-colour/src/spectrum.rs` (caller-side colouring in the demo)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `jeffreys_sheet_velocity` | 2.964 m/s | ±0.005 | required | ρgH²sinα/(3μ), H = 2 m, μ = 1000 Pa·s, α = 5° |
| `flow_stops_at_yield_thickness` | 0.450 m | ±5% | target | τy/(ρg sinα), τy = 1000 Pa, ρ = 2600 |
| `lava_volume_conserved` | 0 | ≤ 1e-9 relative | required | vent input − stored |
| `higher_effusion_runs_farther` | > 1.0 | — | target | runout ratio, 2× effusion rate |
| `lava_256x256_step` | ≤ 4 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A basalt flow channelling down a slope and forming levées
- The flow front stalling as it cools
- A runny vs a sticky lava side by side