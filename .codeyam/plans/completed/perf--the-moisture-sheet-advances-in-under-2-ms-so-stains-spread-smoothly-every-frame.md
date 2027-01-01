---
title: "perf -- The moisture sheet advances in under 2 ms so stains spread smoothly every frame"
mode: backend
createdAt: "2026-12-30T02:33:34Z"
prefix: "perf"
source: manual
---

## Summary

The moisture demo (water soaking into paper, cloth, wood and plaster, leaving stains and coffee rings) steps a 37 × 37 sheet. That is about 1,400 cells, one of the smallest grids in the project. Yet its browser step ceiling is `moisture 65` / `moisture_simd 25` in `site/bench-budget.txt`, against 3–6 for most demos. The cost is so high that the page deliberately steps only 2–10 times a second (`setTimeout` with a 100–500 ms delay in `site/demos/moisture/demo.js`), so wetting fronts move in visible jumps. On a grid this small the cost has to be per-step overhead, not grid size. The likely sources are the backward-Euler Newton/PCG capillary solve in `step_diffusion` (6 Newton iterations, each a PCG solve, plus fresh `Vec`s for fluxes, `u`, `inv_d` and `rhs` every call), the `moisture.clone()` in `diffuse_and_advect`, and re-baking two RGBA textures per panel into new `Vec`s on every advance. This plan profiles the advance, removes the dominant cost bit-identically, and then lets the demo step every frame.

## Key Decisions

- **Bit-identical moisture.** `determinism_golden_matches` and the sorptivity, mass-conservation and coffee-ring acceptance tests in `crates/simbiguity-moisture/src/lib.rs` must stay green unchanged. Any solver change keeps the same arithmetic order, or it is not made.
- **Profile first.** Add a native ratio test of one `MoistureView::advance(0.1)` for each scene kind, and an ignored phase breakdown covering infiltrate, diffuse (Newton iterations, PCG iterations per Newton), solute advection, evaporation and texture rebake. Report the PCG iteration counts. If the solver is iterating far more than a 1,400-cell problem needs, that is the finding.
- **Allocation-free warm steps.** Scratch buffers for the solver and the baked pixels live in the sheet or view and are reused, matching the project's alloc-free rule. `crates/simbiguity-moisture` may already have an alloc test, in which case extend it to the full `advance`.
- **Then make it smooth.** Once an advance fits a frame, change the page to step on the shared frame loop (`startFrameLoop`) with the same simulated seconds per wall second, so the drying speed the user sees is unchanged.

## Implementation

### 1. Ratio test and phase breakdown

**File**: `crates/simbiguity-moisture-wasm/src/scene.rs` (tests module; split into a new sibling tests file if scene.rs is at its size limit)

Add `moisture_advance_cost` (`#[ignore = "same_run_ratio"]`, using `measure_interleaved_ratio` / `check_ratio_budget`) and an ignored per-phase print.

### 2. Reuse solver scratch

**File**: `crates/simbiguity-moisture/src/solver.rs`, `crates/simbiguity-moisture/src/step.rs`

`step_diffusion` takes a scratch struct owned by the sheet instead of allocating `flux_x`, `flux_y`, `u`, `inv_d` and `rhs`. `diffuse_and_advect` keeps its "before" copy in a reused buffer.

### 3. Bake into existing texture buffers

**File**: `crates/simbiguity-moisture-wasm/src/bake.rs`

`bake_panel_pixels` writes into the existing `tex.pixels` rather than returning new `Vec`s.

### 4. Cut whatever else the breakdown names

If the PCG iteration count dominates, try a warm start from the previous step's `u` only if it is bit-identical in outcome. Otherwise improve the preconditioner and record the honest numbers.

### 5. Step every frame and tighten the ceiling

**File**: `site/demos/moisture/demo.js`, `site/bench-budget.txt`

Move stepping onto `startFrameLoop` and lower `moisture` / `moisture_simd` to the measured value plus the usual headroom.

## Reused existing code

- `MoistureView::advance` in `crates/simbiguity-moisture-wasm/src/scene.rs`, `rebake_panels` in `crates/simbiguity-moisture-wasm/src/bake.rs`
- `step_diffusion` in `crates/simbiguity-moisture/src/solver.rs`
- `startFrameLoop` / `FramePacer` in `site/js/frame-pacer.js`
- `measure_interleaved_ratio`, `check_ratio_budget` in `crates/simbiguity-core/src/timing.rs`
- `determinism_golden_matches` in `crates/simbiguity-moisture-wasm/src/determinism.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `determinism_golden_matches` | 0 | — | required | moisture state unchanged bit for bit |
| `moisture_advance_cost` | ≤ 2 | — | target | ms per 0.1 s advance, paper scene, reference machine |
| `moisture_advance_cost` | 0 | — | target | heap allocations per warm advance |
| `moisture_advance_cost` | ≤ 6 | — | advisory | browser `moisture` max_ratio after tightening (today 65) |

## Scenarios to Demonstrate

- A coffee drop spreading on paper smoothly at 60 fps
- Plaster's two panels drying at warm-dry against cold-humid air
- Glass, where nothing soaks in, with the cheapest possible advance