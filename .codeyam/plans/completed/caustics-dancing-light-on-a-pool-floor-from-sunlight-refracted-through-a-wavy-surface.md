---
title: "Caustics: dancing light on a pool floor from sunlight refracted through a wavy surface"
mode: ui
createdAt: "2026-12-14T13:58:45Z"
source: manual
---

## Summary

The bright, moving net of light on the floor of a pool or a stream bed is a
**caustic**: each wave crest acts as a small lens that focuses sunlight. It is one of
the most recognisable things about water and it follows directly from Snell's law.
`simbiguity-optics` traces rays through lenses (`trace_surface` in
`crates/simbiguity-optics/src/trace.rs`) and `simbiguity-waves` makes wavy surfaces
(the ripple tank and the ocean), but nothing joins them. This plan adds a
**caustics** module to `simbiguity-optics`: given a water-surface height grid, a sun
direction and a depth, it computes the irradiance pattern on the floor. A renderer
then projects that as a light map.

## Key Decisions

- **Refract a grid of rays and measure area change**: each surface cell's ray is
  refracted (n = 1.333) and hit against the floor; irradiance is the ratio of the
  source cell's area to the projected cell's area (the "caustic mesh" method,
  energy-conserving by construction), with Fresnel transmission loss.
- **Height field is plain input** (`&[f64]`), so the ripple tank, the ocean or a
  game's own water drive it; sun direction comes from `simbiguity-sky` via the caller.
- **Lives in optics** because it is geometric optics; optics is a calculator crate,
  so it stays in `NOT_STEPPED`.
- **Usable alone or inside a game**: a pure function of plain inputs returning an
  irradiance grid at game-texture resolution, with a real-time budget test marked
  `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY`.

## Implementation

### 1. Caustics module

**New file**: `crates/simbiguity-optics/src/caustics.rs`

`caustic_irradiance(heights, cell_size, sun_dir, depth, n_water) -> CausticMap`,
`fresnel_transmittance(cos_i, n1, n2)`; exported from `crates/simbiguity-optics/src/lib.rs`
and listed in `crates/simbiguity-optics/capabilities.toml`.

### 2. Bridge and demo

**New file**: `crates/simbiguity-optics-wasm/src/lib.rs`

A new bridge for optics (none exists today), registered like the others.

**New file**: `site/demos/caustics/index.html`

A pool whose surface is the ripple tank (touch to make ripples), with the floor lit
by the computed caustic; sliders for depth and sun height; a single-bump "water lens"
showing the focus depth.

### 3. Public API and changelog

**File**: `CHANGELOG.md`

Note the new module; regenerate `api/simbiguity-optics.txt`.

## Reused existing code

- `trace_surface`, `Surface`, `ExactRay` from `crates/simbiguity-optics/src/trace.rs`
- `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `solar_position` from `crates/simbiguity-sky/src/sun.rs` (caller side)
- The ripple tank in `crates/simbiguity-waves/src/tank.rs` (demo's surface source, via the caller)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flat_surface_gives_uniform_light` | 1.0 | ±1e-12 | required | irradiance ratio everywhere |
| `normal_incidence_transmittance` | 0.9796 | ±1e-3 | required | 1 − ((n−1)/(n+1))², n = 1.333 |
| `caustic_energy_conserved` | 0 | ≤ 1e-9 relative | required | power in × T = power on floor |
| `water_lens_focal_depth` | 1.00 m | ±5% | target | f = nR/(n−1), R = 0.25 m |
| `caustics_256x256` | ≤ 2 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A still pool: an evenly lit floor
- Gentle ripples: a soft dancing net of light
- A single drop: a bright focused ring that moves outward
- Changing depth: caustics sharpest at one depth, blurring beyond it