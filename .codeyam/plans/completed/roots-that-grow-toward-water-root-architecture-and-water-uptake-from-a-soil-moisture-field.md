---
title: "Roots that grow toward water: root architecture and water uptake from a soil-moisture field"
mode: ui
createdAt: "2026-12-14T13:58:46Z"
source: manual
---

## Summary

Half of a plant is underground. Roots grow down (gravitropism), branch at regular
spacing, bend toward wetter soil (hydrotropism), and draw water at a rate set by the
difference in water potential between soil and root. This plan adds a `roots` module
to `simbiguity-plants`: a root-tip growth model in the style of ArchiSimple (Pagès et
al. 2014) and a root water-uptake sink. Its input is a soil-moisture grid the caller
supplies, for example from `simbiguity-moisture`'s Richards solver. Its output is the
water removed per cell, which the caller hands back. Drought, wilting and root
competition between neighbouring plants follow from that exchange.

## Key Decisions

- **Root tips as agents** with elongation rate, gravitropic and hydrotropic bending,
  branching density and lifespan per root order; seeded.
- **Uptake by potential difference** (Feddes-style reduction near wilting, −1.5 MPa),
  so transpiration demand is met in wet soil and falls off in dry soil.
- **Soil is plain data**: a 3D grid of water content or potential, passed by slice.
  No dependency on `simbiguity-moisture`; the demo couples them.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Roots module

**New file**: `crates/simbiguity-plants/src/roots.rs`

`RootSystem::new(species, seed)`, `grow(dt, soil: &SoilGrid)`, `uptake(soil, demand)
-> Vec<f64>`, `segments()`, `total_length()`. Root traits per species in
`crates/simbiguity-plants/src/species.rs`. Export, list in capabilities, regenerate
`api/simbiguity-plants.txt`, note in `CHANGELOG.md`.

### 2. Bridge and demo

**File**: `crates/simbiguity-plants-wasm/src/lib.rs`

**File**: `site/demos/garden/index.html`

A cut-away soil panel below the garden tree: roots grow, a watering can wets one side
and roots turn toward it; a drought slider shows uptake falling and leaves wilting.

## Reused existing code

- `Species` from `crates/simbiguity-plants/src/species.rs`
- `BranchSegment` from `crates/simbiguity-plants/src/types.rs` (same segment shape for roots)
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `simbiguity-moisture`'s Richards grid (caller-side coupling in the demo)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `taproot_length_grows_linearly` | 0.30 m | ±1e-9 | required | 1 cm/day for 30 days, no obstacles |
| `roots_turn_toward_wet_soil` | > 0 | — | required | root-length centroid shift toward the wet side |
| `uptake_meets_demand_in_wet_soil` | 0 | ≤ 1e-9 relative | required | uptake − demand |
| `no_uptake_below_wilting_point` | 0 | 0 | required | soil at −1.5 MPa or drier |
| `roots_deterministic` | 0 | 0 | required | same seed → identical root system |

## Scenarios to Demonstrate

- A seedling's taproot growing straight down
- Watering one side: roots bending toward it
- A drought: uptake falling, then stopping
- Two neighbouring plants competing for the same water