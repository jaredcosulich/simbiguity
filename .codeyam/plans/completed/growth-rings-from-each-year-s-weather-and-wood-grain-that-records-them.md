---
title: "Growth rings from each year's weather, and wood grain that records them"
mode: ui
createdAt: "2026-12-14T13:58:46Z"
source: manual
---

## Summary

A tree records its life in its rings: wide in good years, narrow in droughts or cold
summers, wide when young and narrower with age. Dendrochronology dates timber by
matching those patterns between trees. `simbiguity-texture` paints oak and walnut
grain with a fixed ring count (`WoodParams::rings` in
`crates/simbiguity-texture/src/wood.rs`). This plan adds a `rings` module to
`simbiguity-plants`: ring width each year from growing-season temperature and soil
moisture with an age trend (a simplified Vaganov–Shashkin model). It also gives the
texture crate a way to paint grain from a list of ring widths, so a plank cut from a
simulated tree shows its own history.

## Key Decisions

- **Ring width = age trend × limiting climate factor** (`min(f_T, f_W)`), with a
  latewood fraction that rises in dry late summers; inputs are plain yearly numbers
  (the caller can take them from `simbiguity-weather`).
- **Texture takes a slice of widths**: `wood_from_rings(&[f64], …)`, so presentation
  never depends on the plants engine.
- **Cross-dating as a teaching tool**: standardised ring indices and a correlation
  function to date one sample against another.
- **Usable alone or inside a game**: pure functions over plain yearly series; a log
  in a game can carry its ring series and render matching end grain.

## Implementation

### 1. Rings module

**New file**: `crates/simbiguity-plants/src/rings.rs`

`RingClimate { growing_temp_c, soil_moisture }`, `ring_widths(species, years: &[RingClimate])`,
`latewood_fraction`, `standardise(widths)`, `cross_date(a, b) -> (offset, r)`. Export,
capabilities, regenerate `api/simbiguity-plants.txt`.

### 2. Grain from rings

**File**: `crates/simbiguity-texture/src/wood.rs`

`wood_from_rings(params: &WoodParams, ring_widths: &[f64], latewood: &[f64], seed, size)`
reusing the existing earlywood/latewood colouring in `wood_with`; regenerate
`api/simbiguity-texture.txt`; note both in `CHANGELOG.md`.

### 3. Demo

**File**: `site/demos/garden/index.html`

"Cut the trunk": an end-grain disc of the garden tree after a century, with a drought
decade you chose visible as narrow rings, and a plank rendered with that grain.

## Reused existing code

- `wood_with`, `WoodParams` from `crates/simbiguity-texture/src/wood.rs`
- `Species` from `crates/simbiguity-plants/src/species.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `one_ring_per_year` | 100 | 0 | required | ring count after 100 years |
| `drought_year_ring_is_narrower` | < 1.0 | — | required | drought ÷ normal width at the same age |
| `age_trend_narrows_rings` | < 1.0 | — | required | year 80 ÷ year 10 under constant climate |
| `trees_cross_date` | > 0.6 | — | target | correlation of standardised indices, same climate |
| `cross_date_finds_offset` | 0 years | 0 | required | recovered offset of a shifted sample |

## Scenarios to Demonstrate

- A century-old oak's end grain with a drought decade
- Two trees from the same valley matched by cross-dating
- A plank whose grain comes from the simulated tree