---
title: "perf -- SIMD stencil kernels for the grid simulations, bit-identical to scalar"
mode: backend
createdAt: "2026-12-17T14:08:26Z"
prefix: "perf"
source: manual
dependsOn: ["perf--measure-every-demo-s-speed-in-the-browser-per-demo-step-encode-and-frame-time-gated-by-ratio-budgets"]
---

## Summary

Speed up the grid simulations with SIMD. About ten engines step 256² f64 grids with stencil updates and no SIMD: morphogenesis, wildfire, lava, glaciers, avalanche, surf, ice, hurricanes, aeolian and life. Where the fluids engine adopted SIMD it gained 1.7–2.2×. This plan adds shared stencil kernels to the SIMD layer and moves each grid engine onto them.

## Key Decisions

- A small set of shared, tested kernels in the math crate: 5- and 9-point Laplacian, upwind advection, gradient, and row-wise map/zip with halo handling. Each engine expresses its update with them instead of hand-written loops.
- Keep f64 and bit-identical results between SIMD and scalar builds (the layer's existing contract), so tests and replays are unchanged. An optional f32 path is out of scope here.
- Remove per-cell bounds checks by iterating over row slices.
- Each engine's real-time budget test (for example wildfire 512² at 4 ms) gets a SIMD-vs-scalar speedup floor in `site/bench-budget.txt`.

## Implementation

### 1. Stencil kernels

**New file**: `crates/simbiguity-math/src/stencil.rs`

Kernels built on `crates/simbiguity-math/src/simd.rs`.

### 2. Engine adoption

**File**: `crates/simbiguity-morphogenesis/src/pattern.rs`

Move the reaction-diffusion update onto the kernels; repeat in wildfire, lava, glaciers, avalanche, surf, ice, hurricanes, aeolian and life.

### 3. Speedup floors

**File**: `site/bench-budget.txt`

Add SIMD speedup rows for each converted engine.

## Reused existing code

- `crates/simbiguity-math/src/simd.rs` (`F64x2`, `F32x4`)
- `crates/simbiguity-fluids` (advect and Poisson SIMD patterns)
- `xtask/src/bench_fixtures.rs` (`SIMD_SPEEDUP_PAIRS`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `stencil_simd_matches_scalar` | 0 | — | required | bit differences between SIMD and scalar results |
| `morphogenesis_256_simd_speedup` | >= 1.5 | — | target | native and browser bench |
| `wildfire_512_simd_speedup` | >= 1.5 | — | target | native and browser bench |

## Scenarios to Demonstrate

- Each converted demo's step time before/after on the browser bench
- Replay of a saved run giving identical results after the change