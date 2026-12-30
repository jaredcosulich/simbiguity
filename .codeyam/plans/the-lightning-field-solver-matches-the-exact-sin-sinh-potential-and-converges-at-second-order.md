---
title: "The lightning field solver matches the exact sin-sinh potential and converges at second order"
mode: backend
createdAt: "2026-12-30T04:45:17Z"
source: manual
---

## Summary

The lightning engine grows its branching discharges from an electric potential solved on a grid, but that solver is only checked against a straight-line answer. `laplace_2d_linear_plate_exact` in `crates/simbiguity-lightning/src/laplace/mod.rs` uses parallel plates, where the exact solution is linear. Any consistent stencil reproduces that exactly, so a wrong coefficient, a boundary-handling bug or a multigrid transfer error that only matters for curved fields would pass. The other tests check only that the residual is small, not that the answer is right. This plan checks `LaplaceGrid2d` and `LaplaceGrid3d` against the classic separable solution `φ = sin(πx)·sinh(πy)/sinh(π)` on the unit square, and its 3D twin `sin(πx)·sin(πy)·sinh(√2·πz)/sinh(√2·π)`. Each grid is checked against the exact discrete solution (does the solver solve its equations?) and against the continuous one (does the grid converge at second order?).

## Key Decisions

- **Two references, two questions.** The 5-point (2D) and 7-point (3D) stencils have exact discrete harmonic solutions of the same form, with `μ` set by `cosh(μh) = 2 − cos(πh)` in 2D and `cosh(μh) = 3 − 2·cos(πh)` in 3D. Matching that to near round-off tests the solver: SOR, multigrid V-cycles, restriction and prolongation. Matching the continuous solution tests the physics, which should be second order.
- **Numbers computed for this plan** with an independent SOR solve of the same 2D problem (fixed `sin(πx)` on the top edge, 0 on the other three). The max error against the continuous solution is 1.109e-3 at 17×17, 2.780e-4 at 33×33 and 6.963e-5 at 65×65, an observed order of 2.00. The discrete-exact error is ≤ 1e-13 once converged. The 3D numbers are to be measured at execution.
- **Every edge is fixed.** Free edge cells fall back to a Neumann-style average in `neighbour_avg_2d`. The test fixes all four edges (all six faces in 3D) so the boundary problem is exactly the textbook one.
- **Tight solve.** Use `solve(1e-12, …)` so solver error sits far below discretization error. If the 2D multigrid path cannot reach 1e-12, that is a finding to fix, not a tolerance to relax.

## Implementation

### 1. Exact-solution tests

**New file**: `crates/simbiguity-lightning/src/laplace/exact_tests.rs`, registered as `#[cfg(test)] mod exact_tests;` in `crates/simbiguity-lightning/src/laplace/mod.rs`

- `laplace_2d_matches_discrete_sin_sinh`: 33×33 and 65×65 (65×65 exercises more multigrid levels). Compare with the discrete-exact solution.
- `laplace_2d_converges_at_second_order_to_sin_sinh`: max error against the continuous solution at 17, 33 and 65. Report log2 of each ratio.
- `laplace_3d_matches_discrete_sin_sin_sinh`: 17³.
- `laplace_3d_converges_at_second_order`: 9³, 17³ and 33³.
- `laplace_2d_field_matches_exact_gradient`: `field_at_cell` at interior cells against `−∇φ` of the continuous solution, at 65×65.

### 2. Fix what a red check exposes

**Files**: `crates/simbiguity-lightning/src/laplace/grid2d.rs`, `crates/simbiguity-lightning/src/laplace/multigrid2d.rs`, `crates/simbiguity-lightning/src/laplace/grid3d.rs`, `crates/simbiguity-lightning/src/laplace/multigrid3d.rs`

Fix the solver, never the expected value. The existing `laplace_solver_residual`, `laplace_2d_linear_plate_exact` and DBM determinism tests stay green.

## Reused existing code

- `LaplaceGrid2d::new`, `LaplaceGrid2d::set_fixed`, `LaplaceGrid2d::solve`, `LaplaceGrid2d::get`, `LaplaceGrid2d::field_at_cell` in `crates/simbiguity-lightning/src/laplace/grid2d.rs`
- `LaplaceGrid3d` equivalents in `crates/simbiguity-lightning/src/laplace/grid3d.rs`
- `SolveResult` in `crates/simbiguity-lightning/src/laplace/mod.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `laplace_2d_matches_discrete_sin_sinh` | ≤ 1e-9 | — | required | max abs error vs the discrete-exact solution, 33² and 65² |
| `laplace_2d_converges_at_second_order_to_sin_sinh` | ≤ 3.0e-4 | — | required | max abs error vs the continuous solution at 33² (independent solve: 2.78e-4) |
| `laplace_2d_converges_at_second_order_to_sin_sinh` | 2.0 | ±0.1 | required | observed order, 33² → 65² |
| `laplace_3d_matches_discrete_sin_sin_sinh` | ≤ 1e-9 | — | required | 17³ |
| `laplace_3d_converges_at_second_order` | 2.0 | ±0.15 | target | observed order, 17³ → 33³ |
| `laplace_2d_field_matches_exact_gradient` | ≤ 0.005 | — | target | max relative field error at 65², interior cells |

## Scenarios to Demonstrate

- The sin·sinh potential on 17², 33² and 65² grids, with the error table halving by four
- The 3D twin on a 17³ grid
- A grounded mast case (the existing residual test) still converging