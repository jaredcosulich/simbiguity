---
title: "Procedural materials fitted to photographs: CC0 scans as calibration, not assets"
mode: backend
createdAt: "2026-12-11T22:55:35Z"
source: manual
---

## Summary

simbiguity generates its surfaces procedurally. `crates/simbiguity-texture/src/` has `wood`, `plaster`, `cloth`, `metal`, `leather`, `stone`, `wallpaper` and `weathering`, each seeded and up to `MAX_SIZE` = 4096. Their parameters were chosen by hand, so close up they read as "good CG" rather than real wood, plaster or fabric.

This plan calibrates the generators against real photographs. Photographed material sets released into the public domain (CC0, for example Poly Haven) supply example images of real 1920s-appropriate surfaces. Two kinds of information are taken from them:
- statistics, measured from the scans: frequency spectrum, colour and roughness distributions, grain direction and spacing, pore and crack density, normal-map slope distributions;
- per-material parameters, found by searching for the generator settings whose output matches those statistics.

The repo keeps only the fitted parameters and the measured statistics, plus small citations, not the scans. Every texture is still procedurally generated, at any resolution, with endless seeded variation and no tiling, but now it has the statistics of the real thing.

## Key Decisions

- **The photographs are calibration data, not shipped assets.** A small `xtask` fitting tool downloads each source, measures it and records the result in a versioned parameter file with the source URL and licence. The scans themselves are never committed, and the tests check generated output against the recorded statistics.
- **Match statistics, not pixels.** The aim is a surface that's indistinguishable at a glance and in close-up, not a copy of one photograph. Use multi-scale measures: radially averaged power spectra, histograms per channel, orientation fields and the slope distribution of the normal map.
- **Respect physical calibration.** Albedo and roughness stay anchored to `simbiguity-materials`' measured reflectances. Photographs give structure and variation, not absolute albedo, which the lighting in a photo distorts.
- **Generators gain parameters only where the photographs prove them needed.** For example, wood ray flecks, plaster trowel marks, a weave's slub and hairiness, a brass patina's spread.

## Implementation

### 1. Material statistics

**New file**: `crates/simbiguity-texture/src/stats.rs`

Define the deterministic measures: radially averaged power spectrum, per-channel histograms, an orientation coherence field and normal-slope distributions. Add distance functions between two sets of measures, with tests on synthetic textures where the answer is known.

### 2. The fitting tool

**New file**: `xtask/src/fit_material.rs`

For each target material, fetch the cited CC0 source, compute its statistics and search the generator's parameters to minimise the distance. Write the fitted parameters and target statistics to a versioned data file under `crates/simbiguity-texture/` with source URL, licence and date. The run must be repeatable.

Start with the surfaces of the first room:
- walnut and oak for the desk and drawers;
- lime plaster and the 1920s wallpaper;
- linen and wool for the bed and curtains;
- aged brass for the lamp and handles;
- worn pine floorboards;
- canvas for Adela's easel.

### 3. Generators gain the parameters they need

**File**: `crates/simbiguity-texture/src/wood.rs` (and the other generators as needed)

Add only the controls the fits show are missing, each with a test of what it does, and record each fitted preset.

### 4. Use them

`simbiguity-props` and the catalog materials use the fitted presets by default, so every room gets them.

## Reused existing code

- `wood`, `plaster`, `leather` and the other generators in `crates/simbiguity-texture/src/`
- `check_size` and `MAX_SIZE` in `crates/simbiguity-texture/src/lib.rs`
- The measured reflectances in `simbiguity-materials` for absolute albedo and roughness

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fitted_spectrum_distance` | ≤ 0.10 | — | target | per material, normalised distance between generated and photographed power spectra |
| `fitted_histogram_distance` | ≤ 0.05 | — | target | per channel, generated vs photographed |
| `albedo_stays_on_measured_value` | 0 | ±0.02 | required | mean albedo shift from the `simbiguity-materials` value |
| `sources_cited_with_licence` | 0 | exact | required | fitted presets without a source URL and CC0 licence |
| `scans_committed` | 0 | exact | required | photograph files committed to the repo |
| `generation_is_deterministic` | 0 | exact | required | byte difference for the same seed, size and preset |

## Scenarios to Demonstrate

- Side by side at 30 cm: the CC0 photograph of walnut and the fitted procedural walnut under the same light
- The fitted plaster wall raked by moonlight at a low angle, showing trowel relief
- Linen bedding in close-up showing weave and slub
- Three seeds of the same fitted material, showing variation without tiling