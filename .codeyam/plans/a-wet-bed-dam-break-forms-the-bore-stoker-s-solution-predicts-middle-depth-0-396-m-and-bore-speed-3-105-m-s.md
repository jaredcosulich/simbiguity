---
title: "A wet-bed dam break forms the bore Stoker's solution predicts: middle depth 0.396 m and bore speed 3.105 m/s"
mode: backend
createdAt: "2026-12-31T07:42:20Z"
source: manual
---

## Summary

The rivers engine (`crates/simbiguity-rivers`, HLL finite-volume shallow-water solver) is checked against two dam breaks today, and both run over a **dry** bed: `dam_break_front_speed` in `crates/simbiguity-rivers/src/field.rs` and `martin_moyce_front_tracks_ritter_before_reflection` in `crates/simbiguity-rivers/tests/validation.rs` compare the wetting front to Ritter's `2·sqrt(g·h0)`. Floods mostly run into water that is already there: a breached dam pouring into a river that is already flowing. In that case the exact solution is different. A rarefaction runs back into the reservoir and a **bore** (a moving hydraulic jump, a shock) runs downstream over a flat **middle state** whose depth `h_m` and speed `u_m` follow from the Rankine–Hugoniot jump conditions. This is Stoker's wet-bed dam break (Stoker, *Water Waves*, 1957, ch. 10.8), tabulated as a benchmark in SWASHES (Delestre et al., *Int. J. Numer. Meth. Fluids* 72 (2013) 269–300, doi:10.1002/fld.3741). No test checks the solver against it. The solver might move a bore at the right speed or the wrong one, and nothing would notice. This plan adds that check.

## Investigation

- `RiverField::new(nx, 1, &bed, dx, 0.0)` with `set_boundaries(Closed, Open, Closed, Closed)` and `set_depth` per cell is how `dam_break_front_speed` builds a 1D channel. The same harness works for a wet bed: set every cell right of the dam to `h_r > 0` instead of 0.
- `GRAVITY = 9.81` lives in `crates/simbiguity-rivers/src/wetdry.rs`. The fluxes are HLL (`crates/simbiguity-rivers/src/hll.rs`) with minmod reconstruction (`reconstruct.rs`). `hll_stationary_uniform_state_is_exact` and `hydraulic_jump_depth_ratio` (the **stationary** Bélanger jump) exist. A **moving** bore's speed and its middle state are never asserted.
- The exact solution for `h_l = 1.0 m`, `h_r = 0.1 m`, `u_l = u_r = 0`, `g = 9.81` was solved here by root-finding the coupled rarefaction/shock relations:
  - rarefaction: `u_m = 2·(sqrt(g·h_l) − sqrt(g·h_m))`
  - shock mass: `S·(h_m − h_r) = h_m·u_m`
  - shock momentum: `S·h_m·u_m = h_m·u_m² + ½·g·(h_m² − h_r²)`
  
  This gives **h_m = 0.39617 m**, **u_m = 2.32135 m/s**, **shock speed S = 3.10513 m/s**, rarefaction head `−sqrt(g·h_l) = −3.1321 m/s`, rarefaction tail `u_m − sqrt(g·h_m) = 0.3499 m/s`. A weak bore (`h_r = 0.5 m`) gives `h_m = 0.72692 m`, `u_m = 0.92336 m/s`, `S = 2.95792 m/s`.

## Key Decisions

- **The tests compute the exact solution in the test helper by bisection, rather than hard-coding the numbers.** The table above is the expected value the helper must reproduce. The helper gets its own unit test, which pins those digits.
- **Two depth ratios** (0.1 and 0.5) cover a strong bore and a weak one. A shock-capturing scheme can get one right by accident.
- **Measure the plateau, not single cells.** `h_m` and `u_m` are averaged over the cells strictly between the rarefaction tail and the bore (with a 5-cell margin each side). The bore position is where depth crosses `(h_m + h_r)/2`. The speed comes from fitting that position at two or more times, so the start-up transient drops out.
- **Grid convergence goes in as a check, not just a single error number.** The L1 depth error over the whole channel must fall when `dx` halves. That proves the agreement is the scheme converging, not a lucky resolution.
- Never loosen the existing Ritter or Bélanger tolerances.

## Implementation

### 1. Exact Stoker solution helper

**File**: `crates/simbiguity-rivers/tests/validation.rs` (or a new `crates/simbiguity-rivers/tests/stoker.rs` if `validation.rs` would pass ~300 lines)

`stoker_exact(h_l, h_r, g) -> StokerState { h_m, u_m, shock_speed, head_speed, tail_speed }` by bisection on `h_m ∈ (h_r, h_l)`, plus `stoker_profile(x, t, …) -> (h, u)`, which returns the four regions (still reservoir, rarefaction fan `h = (2·c_l − x/t)²/(9g)`, plateau, undisturbed tailwater).

### 2. Validation tests

- `stoker_exact_middle_depth`, `stoker_exact_bore_speed`: the helper reproduces the table above to 1e-5.
- `wet_bed_dam_break_middle_depth_matches_stoker`, `wet_bed_dam_break_middle_velocity_matches_stoker`: `nx = 2000`, `dx = 0.01`, dam at cell 800. Run to `t = 1.5 s`, which is before any wave reaches either boundary. Assert the plateau `h_m` and `u_m`.
- `wet_bed_dam_break_bore_speed_matches_stoker`: bore position at `t = 0.75, 1.0, 1.25, 1.5 s`, least-squares slope = `S`.
- `weak_bore_middle_depth_matches_stoker`, `weak_bore_speed_matches_stoker`: the same quantities at `h_r = 0.5`.
- `wet_bed_dam_break_converges_under_refinement`: L1 depth error against `stoker_profile` at `dx = 0.02, 0.01, 0.005`. Each halving reduces it.
- `wet_bed_dam_break_conserves_water`: `water_volume()` is unchanged until the waves reach the open boundary.

### 3. Capability

**File**: `crates/simbiguity-rivers/capabilities/` (the dam-break capability TOML). Add the Stoker/SWASHES reference and the new test names to `proves`.

## Reused existing code

- `RiverField`, `Boundary`, `set_depth`, `step`, `state().depth()/hu()`, `water_volume()` from `crates/simbiguity-rivers/src/field.rs`
- `GRAVITY` from `crates/simbiguity-rivers/src/wetdry.rs`
- The channel set-up of `dam_break_front_speed` (`crates/simbiguity-rivers/src/field.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `stoker_exact_middle_depth` | 0.39617 | ±1e-5 | required | m; analytic Rankine–Hugoniot + Riemann invariant, h_l/h_r = 1.0/0.1 (Stoker 1957; SWASHES doi:10.1002/fld.3741) |
| `stoker_exact_bore_speed` | 3.10513 | ±1e-5 | required | m/s; the helper's analytic shock speed |
| `wet_bed_dam_break_middle_depth_matches_stoker` | 0.39617 | ±1% | required | m; plateau mean, dx = 0.01 m, t = 1.5 s |
| `wet_bed_dam_break_middle_velocity_matches_stoker` | 2.32135 | ±2% | required | m/s; plateau mean of hu/h |
| `wet_bed_dam_break_bore_speed_matches_stoker` | 3.10513 | ±2% | required | m/s; slope of bore position against time |
| `weak_bore_middle_depth_matches_stoker` | 0.72692 | ±1% | required | m; h_r = 0.5 m |
| `weak_bore_speed_matches_stoker` | 2.95792 | ±2% | required | m/s; h_r = 0.5 m (u_m = 0.92336 m/s is asserted in the same test at ±2%) |
| `wet_bed_dam_break_converges_under_refinement` | ≥ 1.5 | — | target | L1(dx)/L1(dx/2) for both halvings 0.02 → 0.01 → 0.005 m |
| `wet_bed_dam_break_conserves_water` | 0 | ≤ 1e-12 | required | relative volume change before any wave reaches the open boundary |

The existing `dam_break_front_speed` (Ritter, ±3%) and `hydraulic_jump_depth_ratio` (Bélanger 3.772, ±3%) keep their tolerances unchanged.

## Scenarios to Demonstrate

- The rivers demo's dam-break preset with water already standing below the dam. A bore with a flat plateau behind it runs downstream, and a readout shows measured vs Stoker `h_m` and bore speed.
- The same preset over a dry bed, for contrast: no bore, a thin tongue at Ritter's `2·sqrt(g·h0)`.