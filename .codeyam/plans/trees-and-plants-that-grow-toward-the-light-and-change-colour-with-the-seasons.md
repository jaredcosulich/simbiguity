---
title: "Trees and plants that grow toward the light and change colour with the seasons"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
dependsOn: ["outdoor-worlds-to-the-horizon-clipmap-terrain-instanced-forests-with-impostors-and-aerial-perspective"]
---

## Summary

Trees are the most common natural object in any outdoor view, and today simbiguity's only tree is a speckled circle painted into the camera-obscura garden (`crates/simbiguity-render-wasm/src/obscura_garden.rs`). This plan adds a new engine, **`simbiguity-plants`**, that **grows** trees and shrubs the way botany explains them: buds compete for light and space (**space colonisation**, Runions, Lane & Prusinkiewicz 2007), shoots bend toward the sun (**phototropism**, from the sun's direction the sky engine computes), branch thickness follows **Leonardo's rule / the pipe model** (`r^n = Σ r_iⁿ`, n ≈ 2), leaves are arranged by **phyllotaxis** at the golden angle, and leaves change colour through the year from the measured spectra of **chlorophyll, carotenoids and anthocyanins** — green in summer, yellow and red as chlorophyll breaks down in autumn. Species (oak, birch, pine, apple, a hedge shrub) are parameter sets, so a learner can see why a forest-grown oak is tall and narrow and a field oak is broad.

## Key Decisions

- **Growth is simulated, not drawn**: each year, attraction points in the crown envelope pull buds; buds in shade (light estimated by a shadow-voxel grid, Palubicki et al. 2009) grow less or die, so trees grown together self-prune into a canopy. Seeded, so the same seed and conditions give the same tree.
- **Sun direction is an input number**: the engine takes a light direction per season (the composing code reads it from `simbiguity-sky`'s `solar_position`), keeping engines independent.
- **Leaf colour from pigments**: leaf reflectance and transmittance spectra built from cited absorption spectra (Lichtenthaler for chlorophyll a/b and carotenoids; anthocyanin from published extracts) in a simplified PROSPECT-style leaf model (Jacquemoud & Baret 1990), mixed by pigment concentrations that follow day of year and temperature. Spectra are converted to RGB with `simbiguity-colour`.
- **Leaves are thin and translucent**: the renderer gets a diffuse-transmission term so sunlit leaves glow from behind — a small addition to the PBR shader, independent of the subsurface plan.
- **Output is geometry data**: branch segments (start, end, radius), leaf transforms and colours. Meshing branches uses `TriMesh::tube`; leaves and whole distant trees use the outdoor plan's transform instancing and impostors.

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-plants/src/lib.rs`

`Species`, `Plant`, `grow_year(light_dir, neighbours)`, `branches()`, `leaves()`; modules `colonisation.rs`, `pipe_model.rs`, `phyllotaxis.rs`, `light.rs` (shadow voxels), `leaf_optics.rs` (all new); `crates/simbiguity-plants/Cargo.toml` and `crates/simbiguity-plants/capabilities.toml` (new). Registered in `xtask/src/architecture_tests.rs`, `ARCHITECTURE.md` and `crates/simbiguity/src/lib.rs`.

### 2. Pigment spectra

**File**: `crates/simbiguity-colour/src/pigment_data.rs`

Chlorophyll a, chlorophyll b, β-carotene and anthocyanin specific absorption at the existing band wavelengths, cited.

### 3. Leaf translucency in the renderer

**File**: `crates/simbiguity-render/src/brdf.rs`

`diffuse_transmission(albedo_t, n·l)` for thin surfaces; `Material` gains `transmission_diffuse`; port to `site/js/shaders/pbr.frag`.

### 4. Bridge and demo

**New file**: `site/demos/garden/index.html`

Grow a tree year by year, change species, put a second tree beside it, scrub through the seasons.

## Reused existing code

- `TriMesh::tube` and `TriMesh::cylinder` from `crates/simbiguity-geometry/src/shapes.rs`
- `Spectrum` and CIE conversion from `crates/simbiguity-colour/src/spectrum.rs`, `crates/simbiguity-colour/src/cie.rs`
- `solar_position` from `crates/simbiguity-sky/src/sun.rs` (called by the composing code, not the engine)
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- transform instancing and impostors from the outdoor-rendering plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `pipe_model_area_conserved_at_forks` | 0 | ≤ 1e-9 | required | n = 2: parent area = sum of child areas |
| `phyllotaxis_golden_angle` | 137.508° | ±0.001° | required | 360°·(1 − 1/φ) |
| `shoots_lean_toward_light` | > 0 | — | required | mean branch direction · light direction, one-sided light vs none |
| `crowded_trees_grow_taller_and_narrower` | > 1.0 | — | target | height/width ratio crowded ÷ open |
| `summer_leaf_reflectance_peaks_in_green` | 550 nm | ±20 nm | required | visible peak of the modelled leaf |
| `plant_growth_deterministic` | 0 | 0 | required | identical branches for same seed, native vs WASM |

## Scenarios to Demonstrate

- An oak grown from a seedling over 50 years, alone in a field
- The same oak grown in a crowded stand
- A birch through the seasons: bud, green, yellow, bare
- A maple turning red in autumn, back-lit leaves glowing