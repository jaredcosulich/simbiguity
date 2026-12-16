---
title: "Wind-blown sand and snow: saltation, ripples and dunes that migrate"
mode: ui
createdAt: "2026-12-14T13:58:45Z"
source: manual
dependsOn: ["wind-field-wind-that-varies-across-a-landscape-slows-near-the-ground-gusts-and-speeds-up-over-hills"]
---

## Summary

Wind moves sand and snow by **saltation**: grains hop when the wind's friction
velocity passes a threshold, and the flux rises with its cube. That one law builds
ripples, migrating barchan dunes, snow drifts behind fences and cornices on ridges.
`simbiguity-snow` has a simple `redistribute_wind_drift`, and `simbiguity-physics`
piles grains (`granular.rs`), but nothing models wind transport. This plan adds a new
engine, **`simbiguity-aeolian`**: Bagnold's threshold and flux laws, plus a
heightfield transport model (Werner 1995 slab model with avalanching at the angle of
repose) that grows and moves dunes and drifts. Sand and snow are parameter sets of
the same physics.

## Key Decisions

- **Physics first, cellular second**: threshold friction velocity
  `u*t = A·√((ρs−ρ)/ρ · g·d)` and Bagnold flux `q = C·√(d/D)·(ρ/g)·u*³` are tested
  closed-form functions. The dune model moves slabs with hop length and deposition
  probability derived from them, and slumps any slope steeper than the angle of
  repose.
- **Wind is an input**: a caller passes friction velocity per cell (from
  `simbiguity-wind` in the demo, or a constant). Shelter in a dune's lee comes from
  the 15° shadow-zone rule, so no wind solve is needed inside the engine.
- **Snow is a material preset** (lower density and threshold, cohesion that rises
  with age, after Li & Pomeroy 1997). Caller code can feed the resulting depth
  changes to `simbiguity-snow`.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-aeolian/src/lib.rs`

`GrainMaterial` (sand, fine sand, fresh snow, old snow), `threshold_friction_velocity`,
`bagnold_flux`, `DuneField::new(heights, cell_size, material)`,
`set_friction_velocity(&[f64])`, `step(dt)`, `height_at(x, z)`. Modules
`transport.rs`, `werner.rs` (slab hopping, shadow zone, avalanching), `error.rs`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-aeolian` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `aeolian` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-aeolian/capabilities.toml` (new);
`api/simbiguity-aeolian.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-aeolian-wasm/src/lib.rs`

**New file**: `site/demos/dunes/index.html`

A sand sea in fast-forward: a flat sheet becoming barchans that march downwind;
switch to snow and a fence collects a drift; a flux-vs-wind plot showing the
threshold and the cube law.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `redistribute_wind_drift` from `crates/simbiguity-snow/src/accumulate.rs` (what the snow preset improves on; caller-side)
- Angle-of-repose talus slumping as written in `crates/simbiguity-terrain/src/hillslope.rs` (pattern to follow; no dependency)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sand_threshold_friction_velocity` | 0.230 m/s | ±0.002 | required | A = 0.1, d = 0.25 mm, ρs = 2650, ρ = 1.225 |
| `bagnold_flux_cube_law` | 0.01439 kg/m/s | ±1e-4 | required | C = 1.8, d = D, u* = 0.4 m/s |
| `no_transport_below_threshold` | 0 | 0 | required | u* < u*t moves nothing |
| `sand_mass_conserved` | 0 | ≤ 1e-9 relative | required | closed domain |
| `slopes_never_exceed_repose` | ≤ 34° | — | required | after avalanching |
| `barchan_speed_inverse_to_height` | 0.5 | ±15% | target | doubling height halves migration speed |
| `dune_field_256x256_step` | ≤ 2 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A flat sand sheet becoming a field of barchans
- Wind just below threshold: nothing moves
- Snow fence collecting a drift on its lee side
- Reversing the wind and watching dune crests flip