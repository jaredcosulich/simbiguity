---
title: "perf -- Faster solvers: sparse factorisation, implicit diffusion and multigrid-preconditioned CG where engines still use slow methods"
mode: backend
createdAt: "2026-12-17T14:08:26Z"
prefix: "perf"
source: manual
---

## Summary

Replace the slowest solvers with faster algorithms. Several engines use methods that scale badly: the thermal network runs a dense LU solve every step (`crates/simbiguity-thermal/src/network.rs`), the circuit solver's dense decomposition of 200 unknowns takes 15.9 ms, morphogenesis and similar engines use explicit time steps limited by stability (`crates/simbiguity-morphogenesis/src/pattern.rs`), and wind and lightning use plain preconditioned conjugate gradient or SOR where fluids already gets 4× from multigrid-preconditioned CG. This plan upgrades them, each checked against its current results.

## Key Decisions

- Sparse direct solves with a reused symbolic factorisation for network problems (thermal, circuits), replacing dense LU; refactor only when the structure changes.
- Implicit or ADI diffusion for stiff reaction-diffusion and heat-like engines, so steps are no longer limited by the explicit stability bound.
- Roll multigrid-preconditioned CG out to wind and lightning, reusing the fluids implementation.
- Each upgrade must agree with the current solver within a stated tolerance on the engine's textbook tests.

## Implementation

### 1. Sparse factorisation

**New file**: `crates/simbiguity-math/src/sparse_lu.rs`

Symbolic and numeric phases; used by `crates/simbiguity-thermal/src/network.rs` and the circuit solver.

### 2. Implicit diffusion

**File**: `crates/simbiguity-morphogenesis/src/pattern.rs`

ADI or implicit steps; extend to other explicit stencil engines where stiffness limits the step.

### 3. Multigrid-preconditioned CG

**File**: `crates/simbiguity-wind/src/mass_consistent.rs`

Use the fluids MGPCG; the same for lightning.

## Reused existing code

- `crates/simbiguity-fluids/src/multigrid.rs`, `crates/simbiguity-fluids/src/poisson/cg.rs` (MGPCG)
- `crates/simbiguity-stigmergy/src/physarum_flow.rs` (existing symbolic factorisation to generalise)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `sparse_lu_matches_dense` | 0 | 1e-10 | required | max relative difference |
| `ladder_1000_dc` | ≤ 10 ms | — | target | today 25.6 ms |
| `morphogenesis_step_speedup_implicit` | >= 3 | — | target | at matched accuracy |

## Scenarios to Demonstrate

- Thermal house demo stepping with a large network
- Morphogenesis pattern forming faster with the same final pattern