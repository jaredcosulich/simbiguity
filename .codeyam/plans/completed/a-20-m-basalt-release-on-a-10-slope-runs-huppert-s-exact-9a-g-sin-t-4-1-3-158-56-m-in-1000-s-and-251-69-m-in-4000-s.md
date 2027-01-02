---
title: "A 20 m² basalt release on a 10° slope runs Huppert's exact (9A²ρg sin α t/4μ)^(1/3) = 158.56 m in 1000 s and 251.69 m in 4000 s, thickening as √x toward its nose"
mode: backend
createdAt: "2027-01-02T07:39:52Z"
source: manual
---

## Summary

The lava solver (`crates/simbiguity-lava/src/solver_flux.rs`, `crates/simbiguity-lava/src/bingham.rs`) is checked on an incline only for a **uniform sheet's instantaneous velocity** (`jeffreys_sheet_velocity` in `crates/simbiguity-lava/tests/acceptance.rs`), and for spreading only on a **flat bed** (Huppert's axisymmetric t^{1/8} front and Nye's Bingham pile in `crates/simbiguity-lava/tests/flat_bed_spreading.rs`). Nothing checks a **finite release running down a slope over time**, which is what a lava flow actually does. In that regime the surface gradient is dominated by the bed slope, the flux is the nonlinear ρgh³ sin α/(3μ), and the current steepens into a front. It exercises the donor-cell face thickness, the `sin_slope` conversion and the adaptive substep over hundreds of substeps on a moving front, none of which a 0.05 s uniform-sheet step reaches. A face thickness that lags, or a slope conversion that drops the bed gradient, would slow the front while leaving the single-step Jeffreys check green.

Huppert (1982b, *J. Fluid Mech.* 121) gives the exact long-time solution for a fixed volume A per unit width of Newtonian fluid released on a plane at angle α (the h ∂h/∂x term is negligible once the current is long compared with h/tan α):

- **h(x, t) = √(μx / (ρg sin α · t))** for 0 ≤ x ≤ x_N, zero beyond
- **x_N(t) = (9A²ρg sin α · t / (4μ))^{1/3}**, so the front grows as **t^{1/3}**

For isothermal basalt (ρ = 2600 kg/m³, μ = 1000 Pa·s, no yield stress) on a **10° slope** with **A = 20 m²**: **x_N = 158.557 m at t = 1000 s** and **251.693 m at t = 4000 s**, a ratio of exactly **4^{1/3} = 1.587401**. Halfway down the current at 1000 s the flow is **0.133789 m** thick.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. The same script stepped the engine's 1D scheme (surface η = bed + h, donor-cell face thickness min(mean, donor), flux ρg h_f³ sin(atan|∇η|)/(3μ), explicit Euler at the engine's 0.22 diffusive CFL, dx = 1 m, closed upstream wall, Huppert's profile at t₀ = 100 s as the start) and read: front (downslope face of the last cell with h ≥ 1 mm) **158.0 m (−0.35%)** at 1000 s and **251.0 m (−0.28%)** at 4000 s, ratio 1.5886 (+0.08%); thickness at x_N/2 **+0.64%** at 1000 s and +0.50% at 4000 s; volume exact. At dx = 0.5 m the thickness error fell to +0.50% / +0.38%.
- **The long-current condition holds.** At 1000 s the thickness gradient is about h/x ≈ 0.001, against tan 10° = 0.176, so the neglected term is under 1% everywhere except the one-cell nose.
- **The API reaches it.** `LavaParams::isothermal(2600.0, 1000.0, 0.0)`, `LavaFlow::new(nx, nz, &bed, dx, LavaKind::Custom(params))`, `set_initial_sheet`, `step`, `state().thickness()`, `state().stored_volume_m3()`. The inclined-bed layout `bed[iz * nx + ix] = (nx − 1 − ix)·dx·tan α` and the closed default boundary are exactly what `jeffreys_sheet_velocity` uses; `step_to_time` in `flat_bed_spreading.rs` steps to an exact time.
- **Not already covered.** No test in `crates/simbiguity-lava` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a release on a slope, a t^{1/3} front, the √x thickness profile, or Huppert's 1982b solution. The flat-bed plan in `.codeyam/plans/completed/` covers the axisymmetric t^{1/8} front and Nye's pile only.

## Key Decisions

- **The closed form is the target.** Expected values come from Huppert's similarity solution, not from a finer run.
- **Start on the similarity profile.** Seed the thickness from h(x, 100 s) with 4-point sub-cell quadrature scaled to exact volume (as `build_huppert_sheet` does for the axisymmetric case), so the front is measured on the similarity branch and not on a dam-break transient.
- **A narrow strip with closed sides.** 300 × 4 cells, dx = 1 m; closed walls keep the flow uniform across the strip, so the 2D solver runs the 1D problem.
- **Fix the solver, not the tolerance.** If a required row misses, check the donor face thickness and the `sin_slope` argument in `solver_flux.rs`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-lava/tests/slope_release.rs` (new)

Helper `run_slope_release() -> SlopeRun`: the 300 × 4 strip on a 10° bed, isothermal basalt, Huppert's profile at 100 s for A = 20 m², stepped to 1000 s and 4000 s, recording the front (downslope face of the farthest cell with h ≥ 1 mm, middle row), the thickness of the cell containing x_N/2, and the stored volume.

- `released_lava_front_on_a_ten_degree_slope_reaches_huppert_x_n_at_1000_s`
- `released_lava_front_reaches_huppert_x_n_at_4000_s`
- `released_lava_front_grows_as_the_cube_root_of_time`: front(4000)/front(1000).
- `released_lava_mid_current_thickness_matches_root_x_over_t`: at 1000 s.
- `released_lava_keeps_its_volume`: stored / initial.

### 2. Fix, if the tests fail

**Files**: `crates/simbiguity-lava/src/solver_flux.rs`, `crates/simbiguity-lava/src/bingham.rs`, `crates/simbiguity-lava/src/solver.rs`

### 3. Capability text

**File**: `crates/simbiguity-lava/capabilities/depth-averaged-bingham-jeffreys-lava-gravity-current.toml`

Add the slope release (t^{1/3} front, √x profile) to `description` and the new tests to `proves`.

## Reused existing code

- `LavaParams::isothermal` (`crates/simbiguity-lava/src/params.rs`), `LavaFlow::{new, set_initial_sheet}` (`crates/simbiguity-lava/src/lib.rs`), `LavaState::{thickness, stored_volume_m3, initial_volume_m3}` (`crates/simbiguity-lava/src/state.rs`)
- `GRAVITY`, `sin_slope` (`crates/simbiguity-lava/src/bingham.rs`)
- `step_to_time` and the sub-cell quadrature of `build_huppert_sheet` (`crates/simbiguity-lava/tests/flat_bed_spreading.rs`)
- The inclined-bed set-up of `jeffreys_sheet_velocity` (`crates/simbiguity-lava/tests/acceptance.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `released_lava_front_on_a_ten_degree_slope_reaches_huppert_x_n_at_1000_s` | 158.557 m | ±2% | required | (9A²ρg sin α t/(4μ))^{1/3}; scheme check 158.0 |
| `released_lava_front_reaches_huppert_x_n_at_4000_s` | 251.693 m | ±2% | required | scheme check 251.0 |
| `released_lava_front_grows_as_the_cube_root_of_time` | 1.587401 | ±1% | required | 4^{1/3}; scheme check 1.5886 |
| `released_lava_mid_current_thickness_matches_root_x_over_t` | 0.133789 m | ±2% | required | √(μx/(ρg sin α t)) at x_N/2, 1000 s; scheme check +0.64% |
| `released_lava_keeps_its_volume` | 1.000000 | ±1e-9 | required | closed strip |

## Scenarios to Demonstrate

- The lava demo with a 20 m² tongue of runny basalt let go on a 10° slope: it runs 159 m in its first 17 minutes but only 252 m after 67 minutes (four times the time, 1.59 times as far), and it stays thickest at its nose.