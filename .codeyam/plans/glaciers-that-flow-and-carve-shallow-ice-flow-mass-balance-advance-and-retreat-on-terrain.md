---
title: "Glaciers that flow and carve: shallow-ice flow, mass balance, advance and retreat on terrain"
mode: ui
createdAt: "2026-12-14T13:59:10Z"
source: manual
---

## Summary

A glacier is a river of ice. Snow accumulates above the equilibrium-line altitude
(ELA), ice deforms under its own weight (Glen's flow law) and slides downhill, and it
melts below the ELA. When the climate warms the ELA rises and the glacier retreats.
Over millennia glaciers carve U-shaped valleys, cirques and fjords. This plan adds a
new engine, **`simbiguity-glaciers`**: the **shallow-ice approximation** on a bed
heightfield, with a mass balance set by elevation and climate. It also outputs an
abrasion rate that the caller can feed to `simbiguity-terrain` to carve valleys.

## Key Decisions

- **SIA with Glen's law, n = 3**, rate factor A from Cuffey & Paterson (2010) by
  temperature; explicit diffusion form with adaptive substeps inside the fixed step.
- **Linear mass balance** with elevation around the ELA (gradient per cited values),
  driven by temperature/precipitation from the caller.
- **Sliding and erosion**: Weertman sliding; abrasion ∝ sliding speed as an output
  field (no dependency on terrain).
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-glaciers/src/lib.rs`

`Glacier::new(bed, cell_size)`, `set_ela(m)`, `set_balance_gradient`, `step(dt)`,
`thickness_at(x, z)`, `surface_velocity_at`, `abrasion_rate()`, `terminus()`.
Modules `sia.rs`, `balance.rs`, `sliding.rs`, `error.rs`.

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-glaciers` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `glaciers` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-glaciers/capabilities.toml` (new);
`api/simbiguity-glaciers.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-glaciers-wasm/src/lib.rs`

**New file**: `site/demos/glaciers/index.html`

A mountain valley from the terrain presets: grow a glacier over centuries, warm the
climate and watch it retreat, and (fast-forward) see the valley carved into a U.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `Heightfield` from `crates/simbiguity-terrain/src/state.rs` (demo bed source, as a slice)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `slab_surface_velocity` | 1.825 m/yr | ±1e-6 relative | required | 2A/(n+1)·(ρg sinα)ⁿ·Hⁿ⁺¹, H = 100 m, α = 5°, A = 2.4e-24 |
| `ice_volume_matches_mass_balance` | 0 | ≤ 1e-9 relative | required | Δvolume − ∫balance |
| `vialov_steady_profile` | 1.0 | ±2% | target | simulated ÷ Vialov thickness, flat bed, uniform accumulation |
| `raising_ela_retreats_terminus` | > 0 | — | required | terminus moves up-valley |
| `glacier_256x256_year` | ≤ 8 ms | — | advisory | one simulated year |

## Scenarios to Demonstrate

- A glacier growing from snowfields to a valley tongue
- A warming century: retreat with the terminus marked by year
- Carving: a V-shaped river valley turned into a U