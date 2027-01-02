---
title: "A well pumped 4 h and switched off leaves the exact Theis-superposition residual drawdown 0.432545 m at 10 m two hours later, while 100 m out it is still deepening to 1.4668× its shut-off value"
mode: backend
createdAt: "2027-01-02T06:50:07Z"
source: manual
---

## Summary

The confined aquifer solver (`crates/simbiguity-groundwater/src/aquifer/solver.rs`, `Aquifer::step_transient`) is checked for a well that **keeps pumping**: Theis drawdown at three radii and times (`grid_well_matches_theis`), the Cooper–Jacob slope (`late_drawdown_follows_cooper_jacob_slope`), Theis convergence (`theis_error_shrinks_when_steps_halve`, all in `crates/simbiguity-groundwater/tests/theis.rs`), and a periodic tidal edge (`crates/simbiguity-groundwater/tests/tidal.rs`). Nothing checks what happens **after the pump stops**. That is the Theis recovery test every hydrogeologist runs in the field, and it exercises a path the pumping tests never touch: `Aquifer::set_well_rate` mid-run, with the right-hand side and any cached factorisation refreshed (`invalidate_factorization`) while the cone of depression is still spreading. A stale well term, a factorisation that is not rebuilt after a rate change, or a storage term that treats the restart as a fresh initial condition would leave the pumping tests green.

By superposition (Theis 1935), a well pumped at Q for time t_p and then shut off leaves a residual drawdown

**s′(r, t) = (Q / 4πT)·[W(u) − W(u′)]**, with u = r²S/(4Tt), u′ = r²S/(4T(t − t_p)), W = E₁,

and close to the well this tends to the Theis recovery line **s′ ≈ (Q/4πT)·ln(t / t′)**. Far from the well the residual drawdown keeps **deepening** after shut-off, because the cone is still travelling outward.

For the existing Theis aquifer (T = 2e-3 m²/s, S = 1e-2, Q = 0.01 m³/s) pumped for t_p = 4 h:

- at t = 6 h (2 h after shut-off): **s′ = 0.432545 m at 10 m**, **0.337046 m at 50 m**, **0.160565 m at 100 m**
- at t = 5 h: **s′ = 0.629437 m at 10 m** and **0.147426 m at 100 m**
- at 100 m the drawdown at shut-off is 0.109465 m, so 2 h later it is **1.4668×** deeper

## Investigation

- **Values** come from a scratch python3 check with `scipy.special.exp1`. Supporting numbers: s(10 m, 4 h) = 1.662419 m and s(50 m, 4 h) = 0.460103 m, so at 10 m the water has recovered to 26.0% of its shut-off drawdown by 6 h. The Theis recovery line gives 0.437124 m at 10 m, 6 h (1.1% above the exact value, as u′ = 0.0174 is small but not zero), so it is a target row, not the required one.
- **The boundary stays out of it.** The existing 251×251 grid of 2 m cells has u ≈ 3.62 at its fixed-head edge at 6 h, the same margin `grid_well_matches_theis` relies on. The check stops at 6 h.
- **The API reaches it.** `confined_theis_aquifer` in `crates/simbiguity-groundwater/tests/theis.rs` builds the aquifer; `Aquifer::add_well` returns the `WellId`; `Aquifer::set_well_rate(id, 0.0)` stops the pump (`crates/simbiguity-groundwater/src/aquifer/mod.rs`); `geometric_schedule`, `run_schedule_to_targets` and `cardinal_ring_drawdown` in the same test file do the stepping and measurement. Restart the geometric schedule from a small step at shut-off, since the head field changes fastest right after it.
- **Not already covered.** No test in `crates/simbiguity-groundwater` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a residual drawdown, a recovery curve, or a mid-run well-rate change against an analytic value. The only groundwater plan this round is the Ferris tidal plan.

## Key Decisions

- **Theis superposition is the target.** Expected values are `theis_drawdown(Q, T, S, r, t) − theis_drawdown(Q, T, S, r, t − t_p)`, never a second simulation.
- **Same aquifer, same tolerance as the pumping test.** ±3% matches `grid_well_matches_theis`, so a recovery miss cannot be blamed on a different grid.
- **Fix the solver, not the tolerance.** If a required row misses, check that `set_well_rate` invalidates the factorisation and that the well RHS is rebuilt in `solver.rs`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-groundwater/tests/theis_recovery.rs` (new; move the shared helpers into a `tests/support/` module rather than copying them if that is cleaner)

Pump for 4 h on a geometric schedule, `set_well_rate(id, 0.0)`, restart the schedule at 5 s, and record ring-averaged drawdown at 5 h and 6 h.

- `residual_drawdown_near_the_well_matches_theis_superposition`: r = 10 m at 5 h and 6 h.
- `residual_drawdown_at_fifty_metres_matches_theis_superposition`
- `residual_drawdown_at_one_hundred_metres_matches_theis_superposition`: r = 100 m at 5 h and 6 h.
- `far_drawdown_keeps_deepening_after_shut_off`: s′(100 m, 6 h) / s(100 m, 4 h).
- `near_well_recovery_follows_the_theis_recovery_line`: target row.
- `a_well_switched_to_zero_matches_a_well_never_switched_on`: an aquifer whose well is set to 0 before the first step shows zero drawdown everywhere (guards the rate-change path itself).

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-groundwater/src/aquifer/mod.rs`, `crates/simbiguity-groundwater/src/aquifer/solver.rs`

### 3. Capability text

**File**: `crates/simbiguity-groundwater/capabilities/darcy-aquifer-wells-and-springs.toml`

Add Theis recovery after shut-off to `description` and the new tests to `proves`.

## Reused existing code

- `Aquifer::{new, add_well, set_well_rate, step_transient, head_at}`, `AquiferConfig`, `Well::new` (`crates/simbiguity-groundwater/src/aquifer/mod.rs`, `crates/simbiguity-groundwater/src/aquifer/solver.rs`)
- `theis_drawdown`, `exponential_integral_e1` (`crates/simbiguity-groundwater/src/wells.rs`)
- `confined_theis_aquifer`, `geometric_schedule`, `run_schedule_to_targets`, `cardinal_ring_drawdown` (`crates/simbiguity-groundwater/tests/theis.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `residual_drawdown_near_the_well_matches_theis_superposition` | 0.432545 m | ±3% | required | r = 10 m, t = 6 h; also 0.629437 m at 5 h (±3%) |
| `residual_drawdown_at_fifty_metres_matches_theis_superposition` | 0.337046 m | ±3% | required | r = 50 m, t = 6 h |
| `residual_drawdown_at_one_hundred_metres_matches_theis_superposition` | 0.160565 m | ±3% | required | r = 100 m, t = 6 h; also 0.147426 m at 5 h (±3%) |
| `far_drawdown_keeps_deepening_after_shut_off` | 1.4668 | ±3% | required | s′(100 m, 6 h) / s(100 m, 4 h) = 0.160565 / 0.109465 |
| `a_well_switched_to_zero_matches_a_well_never_switched_on` | 0.0 m | ≤ 1e-12 m | required | every cell, after 1 h |
| `near_well_recovery_follows_the_theis_recovery_line` | 0.437124 m | ±3% | target | (Q/4πT)·ln(t/t′) at 10 m, 6 h; 1.1% above the exact value |

## Scenarios to Demonstrate

- The aquifer demo with the well pumped for four hours and then switched off: the water level beside the well climbs most of the way back within two hours, while a monitoring point 100 m out is still falling.