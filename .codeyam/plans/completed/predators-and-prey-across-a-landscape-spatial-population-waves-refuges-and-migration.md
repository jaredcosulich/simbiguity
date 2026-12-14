---
title: "Predators and prey across a landscape: spatial population waves, refuges and migration"
mode: ui
createdAt: "2026-12-14T13:58:47Z"
source: manual
---

## Summary

`simbiguity-life` models predator–prey cycles (`LotkaVolterra` in
`crates/simbiguity-life/src/populations.rs`) and a three-species garden, but every
population lives at a single point. Real populations spread out. An invasion moves as
a wave at speed 2√(rD) (Fisher–KPP). Prey survive in refuges predators can't reach.
Predator–prey systems break into spiral waves and patches, and herds migrate with
the seasons. This plan adds a `spatial` module to `simbiguity-life`: reaction–diffusion
population dynamics on a habitat grid. The caller supplies habitat quality per cell,
for example from terrain slope or vegetation, and a game can ask "how many deer are
in this valley".

## Key Decisions

- **Same local dynamics as the existing models**, plus diffusion and optional
  advection (migration toward better habitat); with D = 0 every cell must match the
  point model exactly.
- **Habitat is plain data**: carrying capacity and movement cost per cell, from any
  source.
- **Stochastic option** for small populations (demographic noise, seeded) so local
  extinction and recolonisation happen.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Spatial module

**New file**: `crates/simbiguity-life/src/spatial.rs`

`SpatialPopulations::new(grid, habitat, species)`, `step(dt)`, `density_at(x, z, species)`,
`total(species)`, `add_refuge(cells)`, `release(x, z, species, n)`. Export from
`crates/simbiguity-life/src/lib.rs`; capabilities; regenerate `api/simbiguity-life.txt`;
changelog.

### 2. Bridge and demo

**File**: `crates/simbiguity-life-wasm/src/lib.rs`

**File**: `site/demos/life/index.html`

A new map panel: release rabbits in one corner and watch the invasion wave; add foxes
and see spirals; paint a refuge; compare total populations with the point model's plot.

## Reused existing code

- `LotkaVolterra`, `LotkaVolterraParams` from `crates/simbiguity-life/src/populations.rs`
- `GardenParams` from `crates/simbiguity-life/src/garden.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `no_diffusion_matches_point_model` | 0 | ≤ 1e-12 | required | every cell vs LotkaVolterra |
| `fisher_invasion_wave_speed` | 1.0 | ±5% | required | 2√(rD), r = 1, D = 0.25 |
| `populations_conserved_by_diffusion` | 0 | ≤ 1e-12 relative | required | diffusion only, closed box |
| `refuge_raises_minimum_prey` | > 1.0 | — | target | min prey with ÷ without refuge |
| `spatial_256x256_step` | ≤ 2 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- Rabbits invading an empty island as a wave
- Foxes following: spirals and patches
- A refuge that saves the prey from collapse
- Seasonal migration toward better grazing