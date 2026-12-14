---
title: "Forests that change over centuries: gap dynamics and succession from competition for light"
mode: ui
createdAt: "2026-12-14T13:58:46Z"
source: manual
---

## Summary

`simbiguity-plants` grows one tree in detail. A forest is a different scale: hundreds
of trees competing for light over centuries. Fast pioneers (birch) fill a clearing,
then slower shade-tolerant trees (beech) grow up under them and take over. When an
old tree falls it opens a gap that restarts the cycle. Crowded stands thin
themselves along Yoda's −3/2 rule. This plan adds a `forest` module to
`simbiguity-plants`: an individual-based **gap model** (JABOWA, Botkin et al. 1972;
SORTIE, Pacala et al. 1996). Each tree is a few numbers (position, diameter, height,
crown) and light reaches it through the canopy above it (Beer–Lambert). Any tree
near the camera can be turned into a fully grown `Plant`, giving games a level of
detail for free.

## Key Decisions

- **Individuals, not cohorts**, so each tree has a position a game can place, a
  species, and a story (when it sprouted, when it fell).
- **Light from neighbours** via the existing `ShadowGrid`, at stand scale, and
  Beer–Lambert extinction through leaf area.
- **Species traits are cited** (shade tolerance, max height, growth rate, longevity)
  for the existing `SpeciesKind` set plus beech and maple.
- **Disturbance inputs**: windthrow, fire (burned cells from `simbiguity-wildfire`
  via the caller) and felling.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. Forest module

**New file**: `crates/simbiguity-plants/src/forest.rs`

`Forest::new(extent, seed)`, `plant_seedling`, `step_year()`, `trees()`,
`basal_area_by_species()`, `disturb(cells)`, `to_plant(tree_id)` (expand to a full
`Plant`). Gap-model growth `dD/dt` with light and crowding modifiers, recruitment
and mortality. Export from `crates/simbiguity-plants/src/lib.rs`; list in
`crates/simbiguity-plants/capabilities.toml`; regenerate `api/simbiguity-plants.txt`;
note in `CHANGELOG.md`.

### 2. Bridge and demo

**File**: `crates/simbiguity-plants-wasm/src/lib.rs`

Forest exports (trees as an instance buffer, species composition over time).

**New file**: `site/demos/forest/index.html`

Scrub 500 years from a bare clearing; a stacked plot of species basal area; click to
fell a giant and watch the gap fill.

## Reused existing code

- `ShadowGrid` from `crates/simbiguity-plants/src/light.rs`
- `Plant`, `Plant::grow_years` from `crates/simbiguity-plants/src/colonisation.rs`
- `Species`, `SpeciesKind` from `crates/simbiguity-plants/src/species.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `beer_lambert_canopy_light` | 0.1353 | ±1e-9 | required | exp(−k·LAI), k = 0.5, LAI = 4 |
| `pioneers_fill_a_fresh_gap` | > 0.5 | — | target | pioneer share of stems at year 10 |
| `shade_tolerant_species_win_late` | > 0.5 | — | target | tolerant share of basal area at year 300 |
| `self_thinning_slope` | −1.5 | ±0.3 | target | log density vs log mean mass (Yoda) |
| `forest_deterministic` | 0 | 0 | required | same seed → identical stand |
| `forest_5000_trees_year` | ≤ 16 ms | — | advisory | one simulated year |

## Scenarios to Demonstrate

- A clearing becoming a birch thicket, then a beech forest
- A storm felling a patch and the gap's recovery
- An overcrowded plantation thinning itself