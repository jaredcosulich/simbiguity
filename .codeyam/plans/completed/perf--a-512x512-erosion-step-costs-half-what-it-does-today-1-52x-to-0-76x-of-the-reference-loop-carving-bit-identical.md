---
title: "perf -- A 512x512 erosion step costs half what it does today (1.52x to 0.76x of the reference loop), carving bit-identical valleys"
mode: backend
createdAt: "2026-12-31T17:27:03Z"
prefix: "perf"
source: manual
---

## Summary

One 1 000-year geological step of the 512×512 Plateau landscape is the terrain engine's benchmark, `erode_512_by_1000_steps_time` in `crates/simbiguity-terrain/tests/acceptance.rs`. Today it measures **~1.52× of `throughput_reference_work_loop(5_000_000)`, 63 ms per step vs a 42 ms reference** (survey table in `crates/simbiguity-core/src/timing.rs`; the test's own doc comment says ~1.6×). Its ceiling is 4.0×. The landscape demo (`site/demos/landscape/`) advances 100 000 years per "Step" and 1 000 000 per "Jump". At 1 000 years per step, that is 100 or 1 000 steps. `controller.js` chunks them, but the total CPU cost scales directly with this benchmark (the demo's own grid size comes from `presetGridSize`). This plan finds where the 63 ms goes and halves it, with the eroded terrain bit-identical.

## Investigation

`LandscapeSim::step_years` (`crates/simbiguity-terrain/src/lib.rs`, line ~223) runs four stages:

1. `FlowRouting::route_d8` (`crates/simbiguity-terrain/src/flow.rs`): a raw D8 receiver scan. If any interior pit exists, it runs a full Priority-Flood (`crates/simbiguity-terrain/src/priority_flood.rs`: binary `MinHeap` plus the Barnes-2014 FIFO pit queue), then a **second** full D8 scan on `filled`. A third flood with `eps = 1e-4` is the fallback. After that come the Braun–Willett stack and the contributing-area accumulation.
2. `step_stream_power` (`crates/simbiguity-terrain/src/stream_power.rs`): implicit O(n) incision walking the stack.
3. `step_hillslope_diffusion` (`crates/simbiguity-terrain/src/hillslope.rs`): an implicit / ADI diffusion over the whole grid, with `scratch`.
4. `relax_talus` (`hillslope.rs`), run for `talus_iterations` sweeps.

- No stage timing exists for the terrain engine. The soft-body engine's `step_timed` / `rubber_ball_stage_timings` pattern (`crates/simbiguity-physics/src/softbody/step.rs`, `softbody_tests.rs`) is the model.
- Determinism guards: `landscape_deterministic` compares two runs, and the storm test compares `height_hash()` of two runs. **No golden hash pins the erosion result**, so an optimisation could silently change the landscape.
- `priority_flood_leaves_no_pits`, `flow_accumulation_sums_to_cell_count`, `steady_state_slope_area_exponent` and `hillslope_diffusion_matches_gaussian` are the correctness tests. They must stay green with their tolerances unchanged.

## Key Decisions

- **Measure before cutting.** Add `LandscapeSim::step_years_timed -> TerrainStageNanos { routing, flood, stream_power, diffusion, talus }` and a diagnostic `erode_512_stage_timings` test. Record the baseline split in the plan journal. The optimisation order follows the measured split, not a guess.
- **Pin the result first.** `plateau_512_height_hash_unchanged_from_golden` is the `height_hash()` after 10 steps, recorded from current code.
- **Likely wins, each kept only if it moves the measured stage:**
  - Skip the second full D8 scan by writing receivers for flooded cells during the flood itself. Priority-Flood already knows each cell's spill neighbour, so `receiver` falls out of the flood with no rescan. It is bit-identical if the tie-break order matches `compute_raw_d8_receivers`'s neighbour order. A test asserts receiver arrays are equal on all four presets.
  - Restrict the heap to the pit-containing region. Cells that drain to the border on the raw surface (the fast-path scan already knows them) are seeded as resolved, so only depression cells enter the heap.
  - Talus: skip sweeps once a sweep moves no mass. Today a fixed `talus_iterations` count always runs. This needs a test that the early-exit result equals the fixed-count result bit for bit.
- **Single-thread.** The scalar `.wasm` must benefit. A parallel path is out of scope.
- The 4.0× ceiling of `erode_512_by_1000_steps_time` is unchanged. A second, tighter ratio check is added.

## Implementation

### 1. Stage timing + golden
**Files**: `crates/simbiguity-terrain/src/lib.rs` (`step_years_timed`, `#[doc(hidden)]` or test-gated, following `SoftBody::step_timed`) and `crates/simbiguity-terrain/tests/acceptance.rs` (`erode_512_stage_timings` `#[ignore = "diagnostic"]`, `plateau_512_height_hash_unchanged_from_golden`).

### 2. Flood writes receivers
**Files**: `crates/simbiguity-terrain/src/priority_flood.rs`, `flow.rs`. Add the test `flood_receivers_match_rescan_on_every_preset`.

### 3. Pit-region-only heap
**File**: `crates/simbiguity-terrain/src/priority_flood.rs`. Add the test `region_flood_matches_full_flood_bit_for_bit` on `LakeBasin` and on random noise grids.

### 4. Talus early exit
**File**: `crates/simbiguity-terrain/src/hillslope.rs`. Add the test `talus_early_exit_matches_fixed_sweeps`.

### 5. Record
Update the `timing.rs` survey row and add `erode_512_step_cost_halved` (`#[ignore = "same_run_ratio"]`).

## Reused existing code

- `LandscapeSim::{preset, step_years, erode_years, state}`, `LandscapePreset` (`crates/simbiguity-terrain/src/lib.rs`, `presets.rs`)
- `compute_raw_d8_receivers`, `FlowRouting::route_d8` (`crates/simbiguity-terrain/src/flow.rs`)
- `run_priority_flood_with_eps`, `MinHeap`, `ordered_f64_key`, `next_strictly_higher` (`crates/simbiguity-terrain/src/priority_flood.rs`)
- `Heightfield::height_hash` (`crates/simbiguity-terrain/src/state.rs`)
- `simbiguity_core::timing::{measure_interleaved_ratio, throughput_reference_work_loop, check_ratio_budget}`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `erode_512_step_cost_halved` | ≤ 0.76 | — | target | median ratio vs `throughput_reference_work_loop(5_000_000)`, 1 step × 5 rounds; today ~1.52× (63 ms / 42 ms, `crates/simbiguity-core/src/timing.rs`) |
| `plateau_512_height_hash_unchanged_from_golden` | 0 | 0 differing bits | required | `height_hash` after 10 steps equals the pre-change golden |
| `flood_receivers_match_rescan_on_every_preset` | 0 | 0 differing receivers | required | Plateau, Mesa, LakeBasin, StormSlope |
| `region_flood_matches_full_flood_bit_for_bit` | 0 | 0 differing bits | required | `filled`, `lake_level`, `lake_depth` |
| `talus_early_exit_matches_fixed_sweeps` | 0 | 0 differing bits | required | heights after talus relaxation |
| `erode_512_routing_stage_ms` | ≤ 50% of today | — | advisory | p50 from `erode_512_stage_timings`, baseline recorded in step 1 |

`erode_512_by_1000_steps_time` keeps `MAX_RATIO = 4.0`. `priority_flood_leaves_no_pits`, `flow_accumulation_sums_to_cell_count`, `steady_state_slope_area_exponent`, `hillslope_diffusion_matches_gaussian` and `talus_relaxes_to_angle_of_repose` keep their tolerances.

## Scenarios to Demonstrate

- The landscape demo's Plateau preset: pressing "Jump" (1 Myr) carves the same valleys as before, with the same height hash, and the readout shows the shorter time per 1 000-year step.
- The LakeBasin preset after a jump: lakes fill to the same levels, showing that the region-only flood changes nothing visible.