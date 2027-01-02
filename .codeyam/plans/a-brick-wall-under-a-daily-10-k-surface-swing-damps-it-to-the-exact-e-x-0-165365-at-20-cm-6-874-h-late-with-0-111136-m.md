---
title: "A brick wall under a daily 10 K surface swing damps it to the exact e^(−x/δ) = 0.165365 at 20 cm, 6.874 h late, with δ = 0.111136 m and the surface flux leading by exactly 3 h"
mode: backend
createdAt: "2027-01-02T06:50:07Z"
source: manual
---

## Summary

The thermal network (`crates/simbiguity-thermal/src/network.rs`, `crates/simbiguity-thermal/src/solver.rs`) is checked against two exact transient-conduction answers for a wall of brick cells, both with a **surface that changes once and then holds** (`crates/simbiguity-thermal/src/transient_conduction_tests/semi_infinite.rs`: the erf profile after a sudden surface step; `crates/simbiguity-thermal/src/transient_conduction_tests/bi_one_wall.rs`: the Bi = 1 plane-wall series). Nothing checks a wall whose outside **keeps swinging**, which is the everyday case: a house wall or the ground under a day–night cycle. It exercises a different path: `ThermalNetwork::set_temperature` on a boundary node every step, with the flows refreshed and the solve run against a moving boundary. A boundary value that is applied one step late, a `refresh_flows` that misses the boundary link, or storage that is lumped inconsistently would shift the phase of the response while leaving both step-change tests green.

For a semi-infinite solid whose surface temperature is T_m + A·sin(ωt), the periodic steady state is exact (Carslaw & Jaeger §2.6; Incropera §5.9):

- **T(x, t) = T_m + A·e^{−x/δ}·sin(ωt − x/δ)**, penetration depth **δ = √(2α/ω)**
- amplitude ratio **e^{−x/δ}**, time lag **(x/δ)/ω**
- surface heat flux amplitude **k·A·√(ω/α)**, leading the surface temperature by exactly **π/4, one eighth of a period**

For catalog brick (k = 0.72 W/(m·K), ρ = 1920 kg/m³, c = 835 J/(kg·K), α = 4.49102e-7 m²/s) and a daily cycle (P = 86 400 s) of amplitude 10 K: **δ = 0.111136 m**. At 0.10 m the swing is **0.406651** of the surface swing and **3.43698 h** late; at 0.20 m it is **0.165365** and **6.87396 h** late. The surface flux amplitude is **91.6206 W/m²** and it leads by **3.000 h**.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. The same script stepped the network's scheme (backward Euler, 400 cells over the existing 1 m wall, half-cell surface link exactly as `run_semi_infinite_wall` builds it, dt = 60 s) for seven days from a uniform 283.15 K wall and fitted the eighth day's harmonic: amplitude 0.406296 at 0.10 m (−0.09%) and 0.165011 at 0.20 m (−0.21%), lags 3.43314 h and 6.86421 h (−0.11%, −0.14%); a ninth-day fit of the surface link flux gave 91.6181 W/m² leading by 2.99545 h. The residue is the start-up transient plus backward-Euler phase error, both well inside the tolerances below.
- **The wall is deep enough.** 1 m is 9δ, so the adiabatic back face reflects ~e^{−16} of the swing.
- **The API reaches it.** `build_brick_wall_chain` and `brick_properties` in `crates/simbiguity-thermal/src/transient_conduction_tests/mod.rs` build the wall; `ThermalNetwork::add_boundary` plus `set_temperature` each step drive the surface; `temperature(cell)` and `flow(surface_link)` give the responses. The harmonic fit is a sin/cos projection over one whole period, as `harmonic_from_projections` does in `crates/simbiguity-groundwater/tests/tidal.rs`.
- **Not already covered.** No test in `crates/simbiguity-thermal` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a periodic surface, a penetration depth, a damping ratio, a thermal lag or the π/4 flux lead. The only other thermal plan this round is the erf / Bi = 1 one.

## Key Decisions

- **The closed form is the target.** Expected values come from δ = √(2α/ω) with the catalog α, not from a finer run.
- **Measure one full period after a seven-day spin-up.** A whole-period projection removes the mean exactly; the spin-up removes the start-up transient to well below the tolerance.
- **Fix the network, not the tolerance.** If a required row misses, check how `set_temperature` on a boundary node enters the next solve in `solver.rs`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-thermal/src/transient_conduction_tests/periodic_surface.rs` (new; add `mod periodic_surface;` to `transient_conduction_tests/mod.rs`)

Helper `run_daily_cycle() -> PeriodicResult`: 400-cell brick chain at 283.15 K, boundary linked through a half-cell slab, surface set to 283.15 + 10·sin(ωt) at the end of each 60 s step, seven days of spin-up, then sin/cos projections of each cell temperature and the surface flow over day eight.

- `daily_swing_at_ten_centimetres_is_e_to_the_minus_x_over_delta`
- `daily_swing_at_twenty_centimetres_is_e_to_the_minus_x_over_delta`
- `daily_swing_arrives_x_over_delta_radians_late`: both depths.
- `surface_heat_flux_amplitude_is_k_a_root_omega_over_alpha`
- `surface_heat_flux_leads_the_surface_by_an_eighth_of_a_day`
- `wall_mean_stays_at_the_surface_mean`: cycle mean at 0.20 m.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-thermal/src/network.rs`, `crates/simbiguity-thermal/src/solver.rs`

### 3. Capability text

**File**: `crates/simbiguity-thermal/capabilities/things-cool-and-warm-over-time.toml`

Add the periodic surface (penetration depth, damping, lag, flux lead) to `description` and the new tests to `proves`.

## Reused existing code

- `build_brick_wall_chain`, `brick_properties`, `BRICK`, `WALL_AREA` (`crates/simbiguity-thermal/src/transient_conduction_tests/mod.rs`)
- `ThermalNetwork::{add_boundary, link, set_temperature, temperature, flow, try_step}` (`crates/simbiguity-thermal/src/network.rs`)
- `wall` (`crates/simbiguity-thermal/src/materials.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `daily_swing_at_ten_centimetres_is_e_to_the_minus_x_over_delta` | 0.406651 | ±1% | required | e^{−0.10/0.111136}; scheme check 0.406296 |
| `daily_swing_at_twenty_centimetres_is_e_to_the_minus_x_over_delta` | 0.165365 | ±1% | required | e^{−0.20/0.111136}; scheme check 0.165011 |
| `daily_swing_arrives_x_over_delta_radians_late` | 6.87396 h | ±1% | required | at 0.20 m; also 3.43698 h at 0.10 m (±1%) |
| `surface_heat_flux_amplitude_is_k_a_root_omega_over_alpha` | 91.6206 W/m² | ±1% | required | k·A·√(ω/α) |
| `surface_heat_flux_leads_the_surface_by_an_eighth_of_a_day` | 3.000 h | ±0.03 h | required | π/4 of the period |
| `wall_mean_stays_at_the_surface_mean` | 283.15 K | ±0.01 K | required | cycle mean at 0.20 m |

## Scenarios to Demonstrate

- The heat-flow demo with a brick wall in a day–night cycle: 10 cm in, the wall swings 40% as much as the outside and peaks three and a half hours later; 20 cm in it swings 17% and peaks nearly seven hours late.