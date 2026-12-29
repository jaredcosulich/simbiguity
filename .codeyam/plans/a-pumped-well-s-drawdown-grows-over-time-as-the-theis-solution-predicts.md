---
title: "A pumped well's drawdown grows over time as the Theis solution predicts"
mode: backend
createdAt: "2026-12-29T23:18:30Z"
source: manual
---

## Summary

When a well starts pumping, the water level around it drops a little more each hour. The Theis formula (1935) gives the exact drop at any distance and any time. The groundwater engine can already run this situation (`Aquifer::step_transient`, a backward-Euler step with `storativity`), but it is only checked against steady answers: Darcy, Thiem (`grid_well_matches_thiem`), Dupuit, and the water balance. Nothing checks that drawdown grows at the right rate over time, which is what the demo's pumping readout shows. This plan adds a Theis transient benchmark, plus the late-time Cooper–Jacob straight-line check, and fixes the transient path if it misses.

## Key Decisions

- **Theis is the textbook transient benchmark.** `s(r,t) = Q/(4πT) · W(u)` with `u = r²S/(4Tt)`, where `W(u) = E1(u)` is the exponential integral. Every groundwater code is validated against it, and it isolates exactly the term that is untested today: storage times the change in head over time.
- **E1 is written in the crate.** Engine crates have zero dependencies, so `exponential_integral_e1` is implemented here, using the power series for u ≤ 1 and a continued fraction above that. It is checked against tabulated values, for example W(0.01) = 4.0379 and W(1) = 0.21938.
- **Reuse the Thiem set-up, on a wider grid.** Keep the 2 m cells, T = 2e-3 m²/s and Q = 0.01 m³/s from `grid_well_matches_thiem`. Use S = 1e-2 and a 251×251 grid, so the fixed-head boundary sits 250 m away. Compare ring-averaged heads at r = 10, 50 and 100 m. Stop by about 7 hours, while u at the boundary is still ≥ 3, so the infinite-aquifer assumption holds. From about 2,500 s, u at r = 10 m is below 0.05, so the late-time window covers about one log cycle. These numbers are a hand calculation, so confirm the stopping time and window empirically at execution. With a confined S of 1e-4 the cone would reach the 124 m boundary of the Thiem grid in about a minute.
- **Separate time error from space error.** Backward Euler is first order in time. The test uses geometrically growing steps (as MODFLOW benchmarks do) and also checks that halving every step reduces the error. A miss is then attributed correctly before anyone changes the solver.
- **No tolerance is loosened.** The ±3% grid tolerance mirrors the existing Thiem test. If the transient path misses, fix it there (for example the storage coefficient's cell area, or the well's Peaceman radius in the transient solve).

## Implementation

### 1. Exponential integral and Theis helper

**File**: `crates/simbiguity-groundwater/src/wells.rs`

Add `exponential_integral_e1(u)` and `theis_drawdown(q_m3_s, transmissivity_m2_s, storativity, r_m, t_s)` next to `thiem_drawdown`, with teaching doc comments and a `GroundwaterError` for non-positive inputs. Unit tests cover the tabulated W(u) values to 1e-5 relative error, and the large-t limit matching Cooper–Jacob.

### 2. Theis transient acceptance test

**File**: `crates/simbiguity-groundwater/tests/acceptance.rs`

Add `grid_well_matches_theis`. Set up a confined aquifer from rest, add the well, then call `step_transient` with growing steps to about 6 hours. Compare the ring-averaged drawdown at r = 10, 50 and 100 m against `theis_drawdown` at three times.

### 3. Late-time slope and step refinement

**File**: `crates/simbiguity-groundwater/tests/acceptance.rs`

Add `late_drawdown_follows_cooper_jacob_slope`. The drawdown gained per tenfold increase in time at r = 10 m should equal `2.303·Q/(4πT)`. Add `theis_error_shrinks_when_steps_halve`.

### 4. Fix the transient path if red

**File**: `crates/simbiguity-groundwater/src/aquifer/solver.rs`

If a Theis test is red, find the cause in `step_transient`, its storage term, or the multigrid transient branch (`crates/simbiguity-groundwater/src/aquifer/multigrid.rs`). The steady tests must stay green at their current tolerances.

### 5. Model card and demo readout

**File**: `crates/simbiguity-groundwater/capabilities/darcy-aquifer-wells-and-springs.toml`

Add Theis (1935) and Cooper–Jacob (1946) to the references and validation list, with the measured errors.

## Reused existing code

- `thiem_drawdown`, `peaceman_radius`, `Well` in `crates/simbiguity-groundwater/src/wells.rs`
- `Aquifer::step_transient` in `crates/simbiguity-groundwater/src/aquifer/solver.rs`
- The grid and ring-average set-up of `grid_well_matches_thiem` in `crates/simbiguity-groundwater/tests/acceptance.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `exponential_integral_e1_matches_tables` | 4.0379 | 1e-5 | required | W(0.01), relative |
| `grid_well_matches_theis` | 0 | 3% | required | relative drawdown error, r = 10/50/100 m, three times |
| `late_drawdown_follows_cooper_jacob_slope` | 0.9163 | 2% | target | metres per log cycle = 2.303·Q/(4πT) |
| `theis_error_shrinks_when_steps_halve` | ≥ 1.5 | — | target | error ratio, full steps ÷ half steps |

## Scenarios to Demonstrate

- Drawdown over time at three distances against the Theis curves
- The late-time straight line on a log-time axis
- Before and after the cone reaches the boundary (the test stops before it does)