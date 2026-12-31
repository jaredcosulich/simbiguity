---
title: "A Coulomb avalanche pile's centre of mass slides down a 30 degree slope like a block, 18.84 m in 4 s, as Savage and Hutter proved"
mode: backend
createdAt: "2026-12-31T20:59:13Z"
source: manual
---

## Summary

The avalanche engine (`crates/simbiguity-avalanche`) is a depth-averaged Savage–Hutter / Voellmy–Salm solver. `crates/simbiguity-avalanche/tests/acceptance.rs` checks its steady chute speed (`voellmy_terminal_velocity_matches_analytic`), arrest on a gentle slope, and mass conservation. It does not check how a *finite* pile of debris moves once released, which is what the demo shows. Savage & Hutter (1989, *J. Fluid Mech.* 199, 177, §4) proved that for a dry Coulomb pile on a uniform incline, the earth-pressure gradient integrates to zero over the pile. However the pile spreads, its **centre of mass slides like a single block**:

```text
a_c = g (sin θ − tan δ cos θ),   s_c(t) = ½ a_c t²,   v_c(t) = a_c t
```

On a 30° slope with basal friction `μ = tan δ = 0.30`, `a_c = 2.35548 m/s²`. After 4 s from rest the centre of mass has moved `18.844 m` down the slope at `9.4219 m/s`, whatever the pile's shape. This plan pins that result.

## Key Decisions

- **Turn the rate-dependent terms off, not the solver.** The Voellmy drag `ρ g ‖u‖²/ξ` is not part of the Savage–Hutter result. The test sets `xi` large enough (`1e9 m/s²`) that drag changes `s_c(4 s)` by less than 1e-4, and sets `entrainment_rate = 0` and `powder_entrainment = 0`. `internal_friction_deg` stays at a realistic 30°. The point is that the Rankine active/passive pressures *do* act and *still* leave the centre of mass on the block trajectory.
- **Slope coordinates.** The grid is horizontal with bed elevation `b(x)`. The engine's bed-parallel gravity is `−g b_x cos θ = g sin θ` (`BedGeometry` in `savage_hutter.rs`). The centre of mass is measured as `Σ hᵢ xᵢ / Σ hᵢ` from `AvalancheState::depth`. Whether the engine's `x` and `h` are horizontal or slope-parallel quantities is confirmed by reading `savage_hutter.rs` at execution, and the slope distance is taken as `Δx_c / cos θ` or `Δx_c` to match. This is a stated conversion, not a fit.
- **A pile that stays clear of the boundary.** The pile is a parabolic cap 10 m long and 1 m deep, centred 10 m from the top of a 120 m `Boundary::Closed` chute, 8 cells wide with walls. It never touches an edge in 4 s, because a wall reaction would break the result. The test asserts that no mass reaches the last 10 cells.
- **Required means required.** A centre of mass off by more than 2% means the friction or pressure terms are inconsistent, which is a physics bug. Fix the solver. Do not widen the band.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-avalanche/tests/acceptance.rs`

Add a `parabolic_pile(width, height, dx, centre_m, half_length_m, depth_m) -> Vec<f64>` helper beside `uniform_chute_bed`, and the tests in Acceptance Values. A second slope, `θ = 38°` with `μ = 0.5`, gives `a_c = 9.80665·(0.615661 − 0.5·0.788011) = 2.17371 m/s²` and `s_c(4 s) = 17.390 m`. It checks that the result is not tuned to one angle.

### 2. Readout

**Files**: `crates/simbiguity-avalanche-wasm/src/readouts.rs`, `site/demos/avalanche/`

Add a "centre of mass" marker and readout to the avalanche demo, with the block-sliding prediction drawn beside it, so a viewer can see the front run ahead and the tail lag while the centre keeps to the block's line.

## Reused existing code

- `AvalancheField::{new, set_boundary, set_depth, step, state}` (`crates/simbiguity-avalanche/src/sim.rs`)
- `VoellmyParams::dry_snow`, `GRAVITY`, `DEG_TO_RAD` (`crates/simbiguity-avalanche/src/voellmy.rs`)
- `Boundary::Closed`, `BedGeometry` (`crates/simbiguity-avalanche/src/savage_hutter.rs`)
- `uniform_chute_bed` in `crates/simbiguity-avalanche/tests/acceptance.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `coulomb_pile_centre_of_mass_travel_30_degrees` | 18.844 | ±2% | required | m at t = 4 s; `½·g(sin30° − 0.3·cos30°)·4²` |
| `coulomb_pile_centre_of_mass_speed_30_degrees` | 9.4219 | ±2% | target | m/s at t = 4 s |
| `coulomb_pile_centre_of_mass_travel_38_degrees` | 17.390 | ±2% | target | m at t = 4 s, `μ = 0.5` |
| `coulomb_pile_spreads_while_centre_slides` | ≥ 1.5 | — | advisory | ratio of pile length at 4 s to its initial length; shows the pressures acted |

`voellmy_terminal_velocity_matches_analytic`, `avalanche_stops_on_gentle_runout_slope` and the mass-conservation test keep their tolerances.

## Scenarios to Demonstrate

- The avalanche demo's release on the open slope, with the centre-of-mass marker tracking the block-sliding line while the front outruns it
- A steeper preset, where the marker and prediction pull ahead together
- A slope gentler than the friction angle, where the pile and marker both stay put