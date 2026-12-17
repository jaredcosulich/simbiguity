---
title: "perf -- No memory allocation inside simulation steps, enforced by an allocation-counting test"
mode: backend
createdAt: "2026-12-17T14:08:26Z"
prefix: "perf"
source: manual
---

## Summary

Stop allocating memory inside simulation steps. Several engines create fresh buffers every step or solve, which costs time and makes WebAssembly memory grow in steps that cause hitches. Examples: `crates/simbiguity-wind/src/mass_consistent.rs` allocates about 25 vectors per solve, including eight grid-sized solver buffers; `crates/simbiguity-groundwater/src/aquifer/solver.rs` clones the head field each solve; `crates/simbiguity-stigmergy/src/physarum_flow.rs` allocates its diagonal and right-hand side and clones a factorisation every step; and `crates/simbiguity-fluids/src/flip/motion.rs` allocates per-step vectors. This plan moves these into reusable scratch buffers and adds a test that keeps steps allocation-free.

## Key Decisions

- Each engine owns its scratch buffers, sized at construction and resized only when the grid size changes.
- A test-only counting allocator verifies that a warmed-up step allocates nothing, for each engine covered.
- Survey every engine for allocations in step paths and fix all of them, not just the examples.
- Results stay bit-identical.

## Implementation

### 1. Allocation-counting test support

**New file**: `crates/simbiguity-core/src/alloc_count.rs`

A test helper wrapping the global allocator.

### 2. Engine fixes

**File**: `crates/simbiguity-wind/src/mass_consistent.rs`

Scratch buffers on the solver; the same in groundwater, stigmergy, fluids (FLIP, multigrid, Poisson) and any others the survey finds.

## Reused existing code

- `crates/simbiguity-fluids/src/multigrid.rs` (existing level storage to extend)
- `crates/simbiguity-core` (shared test helpers)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `warm_step_allocates_nothing` | 0 | — | required | allocations per step after warm-up, each covered engine |
| `wind_solve_speedup` | >= 1.1 | — | advisory | before vs after |

## Scenarios to Demonstrate

- Wind demo with interactive edits and no frame hitches
- Allocation report per engine before and after