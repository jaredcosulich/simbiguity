---
title: "Water that soaks in: moisture, stains and coffee rings in paper, cloth, wood and plaster"
mode: ui
createdAt: "2026-12-08T00:11:29Z"
source: manual
---

## Summary

Water does more than splash: it soaks into paper, cloth, wood, plaster and brick, darkens them, spreads, carries dissolved colour, and leaves rings and tide-marks as it dries. simbiguity has the pieces around this — rain-wetness for rendering (`wet_material` in `crates/simbiguity-render/src/rain.rs`), a `wetness` modifier in `simbiguity-materials`, liquid water in `simbiguity-fluids`, and reactions like lemon-juice ink and paper scorch in `simbiguity-chemistry` — but nothing models water *entering* a material. This plan adds a new engine, **`simbiguity-moisture`**: moisture transport through porous materials (capillary uptake by sorptivity, diffusion of moisture content, evaporation to the air by humidity and temperature), carrying a dissolved solute (ink, tea, coffee) that deposits where water evaporates — which produces the **coffee-ring effect** naturally. Its output (moisture content and stain concentration per cell) drives the renderer's wetness and an albedo stain map.

## Key Decisions

- **A new engine crate**, layer 3: moisture transport is its own concern, not thermal (different physics) and not fluids (no free surface flow). Added to `ARCHITECTURE.md` and the `LAYER_TABLE` in `xtask/src/architecture_tests.rs`, with a `capabilities.toml` model card and a `-wasm` bridge or a section in an existing bridge.
- **Physics, textbook-first**: 1D/2D nonlinear diffusion of moisture content `θ` with diffusivity `D(θ)` (Richards-type, exponential form), calibrated so free uptake follows `i = S·√t` (sorptivity `S`, Hall & Hoff, *Water Transport in Brick, Stone and Concrete*). Evaporation by a mass-transfer coefficient and vapour-pressure deficit (Magnus formula for saturation pressure). Solute advects with the water and is left behind on evaporation, so it accumulates at the drying edge (Deegan et al. 1997).
- **Material data is cited** in `simbiguity-materials`: porosity, sorptivity, saturated moisture content for paper, cotton, linen, oak, pine, brick, lime plaster, concrete, soil; `None` for non-porous materials (glass, metals, porcelain glaze).
- **Surfaces as 2D grids on a sheet**, with an optional thickness; enough for paper, cloth, a tablecloth, a plaster wall patch. Volumetric soaking of a wood block is out of scope (stated in the model card).
- **Deterministic implicit step** (backward Euler with a fixed small number of Newton iterations) so large `dt` stays stable.

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-moisture/src/lib.rs`

`Sheet` (grid, material properties), `step`, `wet_at(point, volume)`, `moisture_content`, `stain`; `crates/simbiguity-moisture/src/evaporation.rs` (new), `crates/simbiguity-moisture/src/solute.rs` (new), `crates/simbiguity-moisture/Cargo.toml` (new), `crates/simbiguity-moisture/capabilities.toml` (new).

### 2. Catalog data

**File**: `crates/simbiguity-materials/src/lib.rs`

A `Porous` (new) block: porosity, sorptivity, saturated moisture content, each `Cited`; filled in `crates/simbiguity-materials/src/catalog.rs`.

### 3. Architecture

**File**: `xtask/src/architecture_tests.rs` and `ARCHITECTURE.md`

Register the crate in the engines layer; add it to the umbrella crate's features in `crates/simbiguity/src/lib.rs`.

### 4. Rendering and demo

**New file**: `site/demos/moisture/index.html`

A sheet of paper and a cotton napkin: click to drip water, tea or ink; watch it spread, darken (via `wet_material`), and dry to a ring. The bridge turns the moisture/stain grids into wetness and albedo textures for the renderer.

## Reused existing code

- `wet_material` from `crates/simbiguity-render/src/rain.rs`
- `apply_wetness` from `crates/simbiguity-materials/src/modifiers.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`, the fixed clock and the Simulation contract from `simbiguity-core`
- the paper and cloth entries in `crates/simbiguity-materials/src/catalog.rs`
- `lemon_juice_ink` from `crates/simbiguity-chemistry/src/catalog.rs` (the house scene can soak the paper first, then heat it)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sorptivity_uptake_after_100_seconds` | 1.0 mm | ±3% | required | S = 0.1 mm/√s, i = S√t |
| `uptake_doubles_when_time_quadruples` | 2.0 | ±2% | required | √t law |
| `magnus_saturation_pressure_20c` | 2.339 kPa | ±0.5% | required | Magnus formula at 20 °C |
| `water_mass_conserved_without_evaporation` | 0 | ≤ 1e-9 | required | relative change over 1000 steps |
| `drying_drop_leaves_ring` | ≥ 2.0 | — | target | stain at rim / stain at centre |
| `non_porous_glass_absorbs_nothing` | 0 | 0 | required | |

## Scenarios to Demonstrate

- An ink drop spreading on paper, wicking faster along the grain direction
- A tea spill on a cotton tablecloth drying to a ring
- The same drop on glass beading and not soaking in
- Damp plaster wall drying faster in a warm, dry room than a cold, humid one