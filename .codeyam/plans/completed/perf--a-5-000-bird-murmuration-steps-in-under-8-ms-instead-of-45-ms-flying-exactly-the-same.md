---
title: "perf -- A 5,000-bird murmuration steps in under 8 ms instead of 45 ms, flying exactly the same"
mode: backend
createdAt: "2026-12-29T23:18:38Z"
prefix: "perf"
source: manual
---

## Summary

The starling murmuration demo flies 5,000 birds, and working out one moment of their flight currently takes about 45 milliseconds on the reference machine. That is nearly three times a whole 60 fps frame, for the simulation alone. The number comes from the same-run survey in `crates/simbiguity-core/src/timing.rs`: `murmuration_5000_birds_step_cost` measures about 1.6× `reference_work_loop(10_000_000)`, which is 45 ms / 28 ms on x86_64. Every other engine's per-step target in the timing inventories is 1–4 ms. In the browser, the flocks demo has one of the highest ratio ceilings in `site/bench-budget.txt` (`flocks` 225), and its SIMD build is worse still (`flocks_simd` 500). This plan profiles the flock step, removes the dominant cost, keeps the flight bit-identical, and tightens the budget so it cannot drift back.

## Key Decisions

- **Same birds, same flight.** The neighbour sets, steering sums and integration order must not change. Before optimising, add a golden state hash of the 5,000-bird flock with a predator after N steps, and keep it green throughout. This is the same pattern as `fluids_room_hash_unchanged_from_golden`. Bit-identical determinism is a project non-negotiable.
- **Profile before choosing.** The step has four phases: `SpatialHash::rebuild`, `k_nearest_visible` / `query_boid_neighbourhood`, steering, and integration. Time each one first, using a test that prints per-phase ms. Suspects from reading the code are listed under step 2, but none is assumed.
- **The SIMD inversion is part of this plan.** `flocks_simd` 500 vs `flocks` 225 is the same step in the same crate. If the profile shows a SIMD-build-specific cost, fix it here. If the cause is `simbiguity_math` SIMD lowering shared with other engines, note it and leave it to the "SIMD builds no slower than plain builds" plan, which owns that seam.
- **Budgets only get tighter.** After the speedup, lower `MAX_RATIO` in `murmuration_5000_birds_step_cost` and the `flocks`/`flocks_simd` browser ceilings to the new measurement plus the usual headroom, and update the survey row in `crates/simbiguity-core/src/timing.rs`.
- **No allocation in the step.** Keep the existing no-allocation rule: add `flock_step_allocates_nothing` if the flock has no allocation test yet.

## Implementation

### 1. Golden flight hash and phase timing

**File**: `crates/simbiguity-flocks/src/tests.rs`

Add `murmuration_flight_hash_unchanged_from_golden`: 5,000 starlings and a falcon, 60 steps, hashing positions and velocities bit for bit. Add an ignored `murmuration_step_phase_breakdown` that prints ms for each phase.

### 2. Cut the dominant phase

**File**: `crates/simbiguity-flocks/src/neighbours.rs`

Likely candidates, to confirm against the profile:
- the ring-expansion search in `k_nearest_visible` re-scanning inner shells as the radius grows;
- a cell size that leaves most queries searching many empty or overfull cells;
- the 8,192-bucket table (`TABLE_SIZE`) being cleared and hashed even though birds occupy a compact cloud. Teschner-hash collisions merge distant cells, which forces extra distance checks.

Fix the dominant one without changing which neighbours are returned or their tie-break order. Ties are broken by agent index.

### 3. Steering and integration loop

**File**: `crates/simbiguity-flocks/src/boids.rs`

If steering is the cost, work from the `sorted_positions` order the hash already builds (cache-friendly), and convert back to agent order only at the end, preserving the summation order per bird.

### 4. Tighten the budgets

**File**: `crates/simbiguity-flocks/src/tests.rs`

Lower `MAX_RATIO` in `murmuration_5000_birds_step_cost`. Update `site/bench-budget.txt` (`flocks`, `flocks_simd`) and the survey row in `crates/simbiguity-core/src/timing.rs`.

## Reused existing code

- `SpatialHash` (`rebuild`, `k_nearest_visible`) in `crates/simbiguity-flocks/src/neighbours.rs`
- `measure_interleaved_ratio`, `check_ratio_budget`, `reference_work_loop` in `crates/simbiguity-core/src/timing.rs`
- `murmuration_5000_birds_step_cost` in `crates/simbiguity-flocks/src/tests.rs`
- The golden-hash pattern of `fluids_room_hash_unchanged_from_golden` in `crates/simbiguity-fluids/tests/parallel_determinism.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `murmuration_flight_hash_unchanged_from_golden` | 0 | 0 | required | differing state bits vs the pre-change golden |
| `murmuration_5000_birds_step_cost` | ≤ 0.3 | — | target | ratio vs `reference_work_loop(10_000_000)` (≈ 8 ms on x86; today ≈ 1.6) |
| `murmuration_5000_birds_step_cost` | ≤ 0.15 | — | advisory | ≈ 4 ms per step |
| `"flocks"` | ≤ 45 | — | advisory | browser ratio ceiling after re-measure (today 225) |
| `"flocks_simd"` | ≤ 45 | — | advisory | SIMD build no slower than the plain build (today 500) |

## Scenarios to Demonstrate

- The per-phase breakdown before and after
- The murmuration with a falcon, identical frame for frame before and after
- Tightened ceilings in `site/bench-budget.txt`