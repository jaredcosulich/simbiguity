---
title: "Ice domes spread at the rate the Halfar solution predicts"
mode: backend
createdAt: "2026-12-29T23:18:25Z"
source: manual
---

## Summary

A dome of ice left on flat ground slowly sags and spreads under its own weight, and there is an exact formula (Halfar, 1983) for how fast its centre sinks and its edge creeps outward. Today the glacier engine is only checked against frozen-in-time answers (the steady Vialov ice cap in `vialov_steady_profile`, an inclined slab, Glen's-law tables). Nothing checks that the solver gets the *timing* of ice flow right in two dimensions. This plan adds the Halfar dome as a time-dependent, fully 2D accuracy test (the standard ice-sheet code benchmark, "test B" in Bueler et al. 2005), shows that the error falls when the grid is refined, and fixes the solver if it misses.

## Key Decisions

- **Halfar, not another steady state.** Vialov checks only where the solver settles. Halfar checks the rate of change and the radial (2D) flux on the staggered grid. Those are the parts a diffusivity-averaging or flux-limiter bug would break while the steady test still passes.
- **Analytic solution (n = 3, flat bed, zero mass balance).** `H(r,t) = H0 (t0/t)^(1/9) [1 − ((t0/t)^(1/18) r/R0)^(4/3)]^(3/7)`, with `Γ = 2A(ρg)³/5` and `t0 = (1/18Γ)(7/4)³ R0⁴/H0⁷`. Use the crate's own `ICE_DENSITY`, `GRAVITY` and `TEMPERATE_A`, so the test cannot pass by using different constants.
- **Suggested geometry, to be confirmed at execution.** R0 = 20 km and H0 = 500 m with temperate `A` give t0 ≈ 280 years. Seed with the exact profile at t0, run to 16·t0 (the centre sinks to about 0.73·H0 and the margin moves out about 17%), and make the domain wide enough that ice never reaches the edge. These numbers come from a hand calculation. Before trusting them, check that the seeded dome actually evolves over the run.
- **Judge the interior and the volume, not the margin pixel.** The analytic margin has an infinite slope that no grid resolves, so the margin position is only advisory. The Vialov test uses the same convention (it compares |x| ≤ 0.75 L).
- **Grid convergence is part of the claim.** The same run at half the cell size must have a smaller interior error. A solver whose error does not shrink is wrong even if one resolution happens to land inside the tolerance.
- **No tolerance is loosened.** If the solver misses, the fix goes in the solver (diffusivity staggering, substep CFL or the limiter in `update.rs` / `solver.rs`). Existing glacier tests keep their current bounds.

## Implementation

### 1. Analytic Halfar helper

**File**: `crates/simbiguity-glaciers/src/sia.rs`

Add a public `halfar_thickness(r_m, t_s, r0_m, h0_m, a)` and `halfar_t0(r0_m, h0_m, a)`, documented as teaching items next to `vialov_thickness`. Add unit tests for: the value at t = t0 is the seed profile; the centre height scales as `(t0/t)^(1/9)`; thickness is zero beyond the margin.

### 2. Halfar acceptance test

**File**: `crates/simbiguity-glaciers/tests/acceptance.rs`

Add `halfar_dome_spreads_at_the_analytic_rate`. Use `GlacierParams::pure_sia()`, a uniform balance of `Some(0.0)`, a flat bed, and `Boundary::OpenEnds` with margin to spare. Seed `set_thickness` from `halfar_thickness` at t0, then `step_years` to 16·t0. Assert the central-height error, the maximum relative error for r ≤ 0.75·R(t), and volume conservation through `total_volume`. Print the margin radius error and report it.

### 3. Grid-refinement check

**File**: `crates/simbiguity-glaciers/tests/acceptance.rs`

Add `halfar_error_shrinks_with_grid_refinement`. Run the same dome at dx and dx/2 and assert that the interior error ratio is at least the target below. If this runs slowly in debug builds, gate it the way the other heavy acceptance tests in the crate are gated.

### 4. Fix the solver if either test is red

**File**: `crates/simbiguity-glaciers/src/update.rs`

If the dome spreads too fast or too slowly, find the cause (for example the diffusivity is averaged onto faces incorrectly, a surface-gradient stencil is wrong on diagonals, or the substep CFL lets the time error dominate) and fix it there. `vialov_steady_profile` and `ice_volume_matches_mass_balance` must stay green at their current tolerances.

### 5. Model card

**File**: `crates/simbiguity-glaciers/capabilities/shallow-ice-approximation-sia-with-glens-flow-law.toml`

Add the Halfar benchmark and its measured error to the capability's references and validation list.

## Reused existing code

- `vialov_thickness`, `vialov_dome_height`, `TEMPERATE_A`, `ICE_DENSITY`, `GRAVITY` in `crates/simbiguity-glaciers/src/sia.rs`
- `Glacier::with_params`, `Glacier::set_thickness`, `Glacier::step_years` in `crates/simbiguity-glaciers/src/glacier.rs`; `total_volume` in `crates/simbiguity-glaciers/src/queries.rs`
- The seeding and interior-comparison pattern of `vialov_steady_profile` in `crates/simbiguity-glaciers/tests/acceptance.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `halfar_dome_spreads_at_the_analytic_rate` | 0 | 2% | required | central thickness relative error at t = 16·t0 |
| `halfar_dome_spreads_at_the_analytic_rate` | 0 | 5% | target | max relative error over r ≤ 0.75·R(t) |
| `halfar_dome_spreads_at_the_analytic_rate` | 0 | 1e-9 | required | relative ice-volume change (zero mass balance) |
| `halfar_error_shrinks_with_grid_refinement` | ≥ 1.5 | — | target | interior error at dx ÷ error at dx/2 |
| `halfar_dome_spreads_at_the_analytic_rate` | ≤ 1.5 | — | advisory | margin radius error in cells |

## Scenarios to Demonstrate

- The dome at t0, 4·t0 and 16·t0 beside the analytic curve (the test prints both)
- The coarse and fine grids side by side, showing the error shrinking
- Zero mass balance: the volume stays constant to 1e-9