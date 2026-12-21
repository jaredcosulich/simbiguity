---
title: "perf -- Heavy simulations off the frame path: incremental lightning growth, fluids under budget, and circuit-3d-parallel pacing"
mode: ui
createdAt: "2026-12-21T21:03:26Z"
prefix: "perf"
order: 10
source: manual
---

## Summary

Three demos spend more than a frame on simulation or setup (real-GPU survey, 2026-12-21):

- **lightning**: the solve-and-grow readout shows **771 ms** and frames drop to 50 ms. The dielectric-breakdown model solves a Laplace field and grows the leader on the main thread.
- **fluids**: the stable-fluids step readout shows **20.2 ms**, over a 16.7 ms frame before any rendering.
- **circuit-3d-parallel**: runs at **30 fps** (every frame 33.4 ms).

All three block the main thread or the frame. This plan moves the heavy work off the frame path, so each demo animates at 60 fps while its physics stays exactly as deterministic as today.

## Key Decisions

- **lightning: grow incrementally.** Solve the Laplace field with a warm start from the previous growth step, plus multigrid or red-black SOR, instead of from zero. Spread the growth across frames, a few segments each, so the leader visibly advances.
  - Run the solver in a worker, reusing the worker pattern from the completed "simulations off the main thread" plan.
  - The strike result must stay bit-identical for a given seed.
- **fluids: hit 16.7 ms all-in.** Profile the pressure solve. The completed SIMD and multigrid solver plans provide the tools. Move the solver to the worker, or to the GPU path that rivers, sea and caustics already use, if that is faster, with the CPU engine kept as the checked answer.
- **circuit-3d-parallel: find the 33 ms frame.** A fixed 33.4 ms every frame looks like a vsync-halving bug, perhaps two presents per frame or an awaited fence, not real cost. Fix the pacing first.
- **Keep determinism.** Every change keeps state hashes identical to today's for the same inputs.

## Implementation

### 1. Lightning incremental solve

**File**: `crates/simbiguity-lightning/src/lib.rs`

Add a warm-started solver and per-step growth. `crates/simbiguity-lightning-wasm` exposes `step_growth(n)`, and `site/demos/lightning/animator.js` drives it each frame from a worker.

### 2. Fluids step budget

**File**: `site/demos/fluids/stepping.js`

Pick the worker or GPU path based on measured step time. The engine work lives in `crates/simbiguity-fluids/src/lib.rs`.

### 3. circuit-3d-parallel pacing

**File**: `site/demos/circuit-3d-parallel/demo.js`

Fix the frame loop, so it renders once per rAF and does not await GPU completion.

## Reused existing code

- The worker stepping pattern from `site/demos/gaits/paddock-worker.js`
- The GPU compute path used by `site/demos/rivers/` and `site/demos/sea/`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lightning_incremental_matches_full_solve` | 0 | 0 | required | identical strike path for the same seed |
| `lightning_main_thread_ms_per_frame` | ≤ 4 | — | target | 771 ms solve measured 2026-12-21 |
| `fluids_step_ms` | ≤ 8 | — | target | 20.2 measured 2026-12-21 |
| `fluids_state_hash_unchanged` | 0 | 0 | required | determinism |
| `circuit_3d_parallel_frame_ms_p95` | ≤ 16.7 | — | target | 33.4 measured |

## Scenarios to Demonstrate

- Lightning: the leader steps down visibly at 60 fps, then the return stroke.
- Fluids "Kettle steam" and "Stir the tank" stay smooth at 60 fps.
- circuit-3d-parallel orbits at 60 fps.