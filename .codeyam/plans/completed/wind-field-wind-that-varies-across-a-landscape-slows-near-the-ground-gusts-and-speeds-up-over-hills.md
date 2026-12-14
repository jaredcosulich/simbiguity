---
title: "Wind field: wind that varies across a landscape, slows near the ground, gusts and speeds up over hills"
mode: ui
createdAt: "2026-12-14T13:58:35Z"
source: manual
---

## Summary

Today wind in simbiguity is one vector for the whole world: `Weather` in
`crates/simbiguity-weather/src/lib.rs` returns a single `wind_now()`, and
`simbiguity-plants` makes its own travelling gust pattern (`WindField` in
`crates/simbiguity-plants/src/grass.rs`) to sway grass. Real wind differs from
place to place: it is slower near the ground (the **log-law boundary layer**),
faster over hill crests (**Jackson–Hunt speed-up**), still in the lee of a ridge,
and full of gusts that drift downwind as visible patches across a meadow
(**Taylor's frozen turbulence**). This plan adds a new engine, **`simbiguity-wind`**:
a seeded 3D wind field over a terrain heightfield that any program can sample with
`wind_at(position)`. That one query then drives grass and branch sway, flock drift,
snow and sand transport, ocean wave growth and wildfire spread, all through the
caller, with no engine depending on another.

## Key Decisions

- **Diagnostic, not a full CFD solve**: a mass-consistent wind model (Sherman 1978,
  the approach WindNinja uses). The log profile `u(z) = (u*/κ)·ln(z/z₀)` is laid over
  the terrain, then adjusted by a variational projection so the field is
  divergence-free and flows around and over hills. It is cheap enough to recompute
  when the mean wind changes, and is checked against analytic answers.
- **Turbulence is synthetic and spectral**: a seeded Kaimal-spectrum (or Mann)
  velocity field generated once with the existing FFT and advected at the mean wind
  (frozen turbulence), so gusts visibly travel and the same seed gives the same gusts.
- **Terrain-following grid**: a horizontal grid with stretched vertical layers
  above a caller-supplied heightfield (a plain `&[f64]`, so terrain need not be
  `simbiguity-terrain`). Roughness length `z₀` per cell (grass, forest, water,
  snow), with a cited table.
- **Consumers keep their APIs**: `GrassField::step_with` already takes a
  `wind_at` closure, so plants switch over in the demo with no plants change.
- **Usable alone or inside a game**: implements `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore for undo, replay and lockstep networking), is seeded through `Rng`, answers cheap point queries so a game can sample it without copying grids, and takes and returns plain numbers (slices, `Vec3`, closures) so a caller couples it to other engines without a crate dependency. A game-scale real-time budget test is added, marked `#[ignore = "realtime_budget"]` and listed in `TIMING_TEST_INVENTORY` (`repo-rules/src/timing_budget.rs`).

## Implementation

### 1. New engine

**New file**: `crates/simbiguity-wind/src/lib.rs`

`WindField::new(heights, cell_size, z0)`, `set_mean_wind(speed, from_deg, reference_height)`,
`step(dt)`, `wind_at(Vec3) -> Vec3`, `gust_envelope_at(Vec3)`. Modules:
`profile.rs` (log law, stability-neutral; displacement height for forests),
`mass_consistent.rs` (projection via a Poisson solve, reusing `SparseMatrix` or a
simple multigrid written in-crate), `turbulence.rs` (Kaimal spectrum through `fft2d`),
`roughness.rs` (cited `z₀` table), `error.rs` (`WindError`).

### 2. Register the new engine

**File**: `repo-rules/src/architecture_tests.rs`

Add `simbiguity-wind` to `LAYER_TABLE` as a layer-3 engine (path dependencies on
`simbiguity-math` and `simbiguity-core` only, `#![no_std]` + `alloc`, opt-in `std`).
Also: the layer diagram and table in `ARCHITECTURE.md`; a `wind` feature (with
`std` pass-through) in `crates/simbiguity/Cargo.toml` and a re-export plus prelude
types in `crates/simbiguity/src/lib.rs`; `crates/simbiguity-wind/capabilities.toml` (new);
`api/simbiguity-wind.txt` (new, from `cargo run -p xtask -- public-api`); an *Unreleased*
entry in `CHANGELOG.md`; and a demo entry in `site/demos/manifest.json`.

### 3. Bridge and demo

**New file**: `crates/simbiguity-wind-wasm/src/lib.rs`

Exports to build a field on a heightfield, step it, and pack a wind texture
(speed + direction per cell at a chosen height) and streamline seeds.

**New file**: `site/demos/wind/index.html`

A valley landscape with streamlines and drifting gust patches; a meadow whose grass
is driven by `wind_at` (via the plants bridge's existing grass path); sliders for
wind speed, direction and roughness; a profile plot of speed against height.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `Lockstep` from `crates/simbiguity-core/src/lockstep.rs` (stepping it beside other engines)
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec2`, `Vec3` from `crates/simbiguity-math/src/vec.rs`
- `fft2d`, `ifft2d` from `crates/simbiguity-math/src/fft.rs`
- `SparseMatrix` from `crates/simbiguity-math/src/sparse.rs`
- `GrassField::step_with` from `crates/simbiguity-plants/src/grass.rs` (the demo's consumer)
- `redistribute_wind_drift` from `crates/simbiguity-snow/src/accumulate.rs` (a consumer, fed by the caller)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `log_law_speed_at_10_m` | 7.084 m/s | ±0.005 | required | u* = 0.5, κ = 0.41, z₀ = 0.03 m |
| `mass_consistent_field_is_divergence_free` | 0 | ≤ 1e-6 s⁻¹ | required | max discrete divergence over a hill |
| `ridge_crest_speed_up` | 0.32 | ±0.08 | target | ΔS ≈ 1.6·H/L, H = 50 m, L = 250 m (Taylor & Lee 1984) |
| `turbulence_sigma_u_over_ustar` | 2.4 | ±10% | target | neutral surface layer |
| `gusts_travel_at_mean_wind` | 5.0 s | ±0.5 s | target | lag of peak cross-correlation, 50 m apart at 10 m/s |
| `wind_field_deterministic` | 0 | 0 | required | same seed → bit-identical field, native and WASM |
| `wind_field_128x128x16_step` | ≤ 4 ms | — | advisory | real-time budget |

## Scenarios to Demonstrate

- A calm morning: light wind, grass barely moving, smooth streamlines
- A gusty afternoon: gust patches rolling across the meadow
- Wind over a ridge: fast at the crest, a sheltered lee behind it
- Forest edge: wind dropping sharply where roughness changes