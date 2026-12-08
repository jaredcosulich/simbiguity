---
title: "Fluids that scale: multigrid pressure solve and narrow-band liquid for finer smoke and water"
mode: backend
createdAt: "2026-12-08T00:11:29Z"
source: manual
---

## Summary

Smoke, steam and water look convincing only at fine resolution, and the cost that grows fastest with resolution is the pressure solve. `simbiguity-fluids` uses conjugate gradient preconditioned with MIC(0) (`crates/simbiguity-fluids/src/poisson.rs`), whose iteration count still grows with grid width — fine at 32³, slow at 64³–128³. Meanwhile liquid simulation (`crates/simbiguity-fluids/src/flip.rs`) solves pressure and stores fields over the whole box even when the water fills a small glass in one corner. This plan makes fluids scale: **multigrid-preconditioned CG** (MGPCG, McAdams, Sifakis & Teran 2010), whose iterations stay nearly constant as the grid grows, and **narrow-band / sparse liquid** (only cells near the water carry particles and unknowns; Ferstl et al. 2016), so a filling glass, a pouring jug or steam over a kettle can run at roughly twice the linear resolution in the same time.

## Key Decisions

- **MGPCG over plain multigrid**: as a preconditioner, a V-cycle need not be perfect on irregular solid boundaries, and CG still guarantees convergence. The existing MIC(0) path remains selectable and is the reference in tests.
- **Geometric multigrid on the existing `Grid`**: restriction by full weighting, prolongation by trilinear interpolation, damped Jacobi smoothing (red–black Gauss–Seidel is sequential-order-dependent but still deterministic; Jacobi chosen because it vectorises with the SIMD plan). Boundary handling follows McAdams' cell classification.
- **Narrow band defined by the level set already used for the surface** (`crates/simbiguity-fluids/src/surface.rs`): particles only within a band of a few cells of the surface; deeper interior cells are kept as grid-only fluid. Volume is checked so water does not vanish.
- **Same answers, faster**: every change is validated by comparing against the current solver on the existing demo scenes (divergence after projection, total liquid volume over time).
- **Exposed as `FluidParams` options** with the fast path as the new default once the comparisons pass.

## Implementation

### 1. Multigrid preconditioner

**New file**: `crates/simbiguity-fluids/src/multigrid.rs`

Grid hierarchy, `restrict`, `prolong`, `smooth`, `v_cycle`; `crates/simbiguity-fluids/src/poisson.rs` gains a `Preconditioner` enum (`Mic0`, `Multigrid`) passed through `project_with_sources`.

### 2. Narrow-band FLIP

**Files**: `crates/simbiguity-fluids/src/flip.rs`, `crates/simbiguity-fluids/src/flip/transfer.rs`, `crates/simbiguity-fluids/src/flip/motion.rs`

Reseed and cull particles to a band; interior cells advect by the grid velocity only.

### 3. Params and demo

**File**: `crates/simbiguity-fluids/src/params.rs`

`preconditioner` and `narrow_band_cells` options. The fluids demo (`site/demos/fluids/`) gains a resolution picker and an iterations / ms readout.

### 4. Benchmarks

**File**: `xtask/src/bench_fixtures.rs`

`poisson_mic0_64`, `poisson_mgpcg_64`, `pour_glass_one_second` (full vs narrow band).

## Reused existing code

- `project_with_sources` from `crates/simbiguity-fluids/src/poisson.rs`
- `Grid`, `Boundary`, `Face` from `crates/simbiguity-fluids/src/grid.rs`
- the level-set surface in `crates/simbiguity-fluids/src/surface.rs`
- the F64x2 SIMD helpers from the SIMD plan, when available (not a dependency)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `mgpcg_matches_mic0_pressure` | 0 | ≤ 1e-6 | required | max relative difference, 32³ room with obstacles |
| `mgpcg_iterations_nearly_constant` | ≤ 1.5× | — | required | iterations at 128³ vs 32³, tolerance 1e-6 |
| `mgpcg_64_iterations` | ≤ 30 | — | target | to relative residual 1e-6 |
| `narrow_band_conserves_volume` | 0 | ≤ 2% | required | liquid volume change over 5 s of sloshing |
| `poisson_mgpcg_64_speedup` | ≥ 3× | — | target | vs MIC(0), same machine |

## Scenarios to Demonstrate

- Smoke rising from a candle at 64³ in real time
- Water poured into a glass at high resolution, narrow band visible in a debug view
- Iteration count readout: MIC(0) vs multigrid as resolution increases
- Empty box (no sources): solver returns immediately