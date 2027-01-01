---
title: "A grid wildfire spreads at the Rothermel head rate and the focal-ellipse flank and backing rates within 3% in every direction"
mode: backend
createdAt: "2027-01-01T15:56:11Z"
source: manual
---

## Summary

The wildfire engine (`crates/simbiguity-wildfire`) gets its point physics right: `fuel_model_1_spread_matches_behaveplus` and `anderson_1982_thirteen_model_spread` pin Rothermel spread to BehavePlus, and `length_to_breadth_ratio` / `head_to_back_ratio` in `crates/simbiguity-wildfire/src/ellipse.rs` implement Anderson (1983) in closed form. But the **grid fire**, meaning the minimum-travel-time (MTT) spread on the 48-neighbour stencil in `crates/simbiguity-wildfire/src/mtt.rs`, is checked only loosely:

- `no_wind_flat_fire_is_circular` asserts a covariance aspect ratio within `1.0 ± 0.05`. A fire that was circular but spread 20 % too slowly would pass.
- `wind_elongates_fire_into_anderson_ellipse` asserts only `LB > 1.8` at 3.5 m/s. It checks neither the head rate nor the backing rate, nor the LB the ellipse model predicts for that wind.

So nothing proves that a fire burning across the landscape advances at the Rothermel rate in the head direction, backs at `R_head / HB`, and flanks at the focal-ellipse rate. Those are the numbers a user reads off the demo. This plan pins the grid fire's directional spread rates, measured from its arrival-time map, to the engine's own analytic `FireEllipse`, and pins the no-wind fire's radius to `R0·t` in every direction.

## Investigation

- **What the grid fire should reproduce.** Under uniform fuel, moisture, wind and slope, Huygens spread from a point ignition gives an ellipse with the ignition at the rear focus. The ray speed at angle `θ` from the head direction is `R(θ) = R_head (1 − e) / (1 − e cos θ)`, which is `FireEllipse::rate_at_angle`. `R_head` comes from `spread_rate_2d` (`crates/simbiguity-wildfire/src/rothermel.rs`), and `e` comes from `FireEllipse::from_head_and_wind`. The MTT method (Finney 2002, cited in `ellipse.rs`) computes arrival times as shortest paths over the stencil. So along any ray the arrival-time gradient dT/dr should be `1 / R(θ)`, up to the stencil's angular discretisation error.
- **The measurement already exists.** `Wildfire::arrival_times` (`crates/simbiguity-wildfire/src/sim.rs`) exposes per-cell arrival times. The test samples cells along rays at `θ = 0°, 45°, 90°, 135°, 180°` from the ignition cell. It fits the slope of arrival time against distance over the outer 60 % of each ray, which drops the ignition-cell start-up, and inverts the slope to a rate. No engine API is added.
- **Stencil angular error.** An MTT stencil's directional rate error comes from the angular gaps between neighbour rays, and it shrinks as the neighbour count grows. The engine uses 48 neighbours, so a 3 % bound on every sampled ray is a fair **required** level. The first step records each ray's actual error before any fix. If a ray misses, the fix goes in the relaxation (`relax_neighbors` / `relax_neighbors_scalar`) or in the per-cell ellipse cache (`ensure_cell_cache`). The tolerance is not widened.
- **Spotting and moisture.** Spotting stays disabled (`set_spotting_enabled(false)`) and dead moisture stays uniform (`set_dead_moisture`), as the existing acceptance tests do, so the expected rates are exactly the analytic ones.

## Key Decisions

- **Compare the grid to the engine's own analytic ellipse, not to a re-derived formula.** The point physics is already pinned to BehavePlus. This plan proves that the spatial solver carries it to the landscape without loss. The expected value for every ray is `FireEllipse::from_head_and_wind(R_head, U).rate_at_angle(θ)` at the test's inputs.
- **Head, flank and back each have their own assertion.** A fire can be the right shape at the wrong size, or the right size at the wrong shape. Pinning rates per direction rules out both.
- **Existing tests stay.** `no_wind_flat_fire_is_circular` and `wind_elongates_fire_into_anderson_ellipse` keep their assertions. The new tests are stricter companions.
- **Slope case too.** A uniform 30 % upslope with no wind runs the same comparison, using `spread_rate_2d` with `dh_dx = 0.3`, because slope goes through the same ellipse path (`rothermel_slope_factor_fm1_tan_0_3` pins the factor itself).

## Implementation

### 1. Arrival-time ray fitting

**Files**: `crates/simbiguity-wildfire/tests/grid_spread.rs` (new), `crates/simbiguity-wildfire/tests/grid_spread_support/mod.rs` (new)

A helper takes `arrival_times`, the grid width and `cell_size_m`, the ignition cell and an angle. It returns the fitted spread rate (least-squares slope of distance against arrival time over the outer 60 % of the reached ray) and the fit's R².

### 2. Tests

**Files**: `crates/simbiguity-wildfire/tests/grid_spread.rs`

- `no_wind_grid_fire_radius_grows_at_r0_in_every_direction`: flat `129 × 129` grid, 4 m cells, fuel model 1, 6 % dead moisture, centre ignition, 16 rays. Every ray's rate must be within 3 % of `spread_rate(fm1, m, 0.0, 0.0)`.
- `wind_driven_grid_fire_head_rate_matches_rothermel`: 3.5 m/s wind along +x, ignition near the upwind edge. The head rate must match `R_head`.
- `wind_driven_grid_fire_back_and_flank_match_focal_ellipse`: the same run. The back, flank (90°) and 45° / 135° rays must match `rate_at_angle`.
- `wind_driven_grid_fire_length_to_breadth_matches_anderson`: the burned-area LB at the final time must match `length_to_breadth_ratio(U)`. LB here is the burned length along the wind axis (cells with arrival `≤ t`) divided by the maximum burned width across it.
- `upslope_grid_fire_matches_slope_ellipse`: a 30 % uniform slope with no wind, the same per-ray comparison.

### 3. Capability record

**Files**: `crates/simbiguity-wildfire/capabilities/*.toml` (the ellipse / MTT capability)

Add the new tests to `proves`.

## Reused existing code

- `spread_rate`, `spread_rate_2d` (`crates/simbiguity-wildfire/src/rothermel.rs`)
- `FireEllipse::from_head_and_wind`, `FireEllipse::rate_at_angle`, `length_to_breadth_ratio`, `head_to_back_ratio` (`crates/simbiguity-wildfire/src/ellipse.rs`)
- `Wildfire::uniform`, `Wildfire::arrival_times`, `Wildfire::set_wind`, `Wildfire::set_dead_moisture`, `Wildfire::set_spotting_enabled`, `Wildfire::ignite_cell` (`crates/simbiguity-wildfire/src/sim.rs`)
- `TerrainGrid::flat` and the acceptance-test setup in `crates/simbiguity-wildfire/tests/acceptance.rs`

## Acceptance Values

Every row except the last is the relative error between the grid fire's fitted rate and the engine's analytic value.

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `no_wind_grid_fire_radius_grows_at_r0_in_every_direction` | ≤ 0.03 | — | required | each of 16 rays vs `spread_rate(fm1, 6 %, 0, 0)`; flat `129²`, 4 m cells |
| `wind_driven_grid_fire_head_rate_matches_rothermel` | ≤ 0.03 | — | required | head ray vs `R_head` from `spread_rate_2d`; 3.5 m/s along +x |
| `wind_driven_grid_fire_back_and_flank_match_focal_ellipse` | ≤ 0.03 | — | required | 45°, 90°, 135° and 180° rays vs `rate_at_angle(θ)`, same run |
| `wind_driven_grid_fire_length_to_breadth_matches_anderson` | ≤ 0.03 | — | required | burned length ÷ max burned width at the final time vs `length_to_breadth_ratio(U)` |
| `upslope_grid_fire_matches_slope_ellipse` | ≤ 0.03 | — | required | each ray vs `rate_at_angle(θ)` with slope-only `R_head`; `tan = 0.3`, no wind |
| `grid_spread_ray_fit_quality` | ≥ 0.999 | — | required | R² of every ray fit above, which guards the measurement itself |

## Scenarios to Demonstrate

- A grass fire lit on a calm, flat meadow spreading as a circle whose radius grows at exactly the Rothermel no-wind rate
- The same fire in a 3.5 m/s wind: a head racing downwind at the Rothermel head rate, flanks and a slow backing fire at the ellipse rates, each labelled with measured against predicted
- A fire climbing a 30 % slope, stretched uphill as the slope ellipse says