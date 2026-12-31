---
title: "perf -- A 256x256 hurricane step holds 2 ms at p99 and the demo meets the 3.0 browser ratio"
mode: backend
createdAt: "2026-12-30T21:03:22Z"
prefix: "perf"
source: manual
---

## Summary

The hurricanes demo (Holland vortex, rain bands, storm surge over a coast) runs at 60 fps on the reference Mac, but with p95 23 ms frames (`site/status/demo-health.json`). Its browser ceilings are almost twice the norm: `max_ratio hurricanes 5.5` and `hurricanes_simd 4.5` in `site/bench-budget.txt`, against the 3.0 most demos meet. Its native gate, `storm_256x256_step` in `crates/simbiguity-hurricanes/tests/acceptance.rs`, checks only the **median** of 21 samples against 2.0 ms, so a step that spikes every few frames passes. This plan holds a 256×256 storm step to 2.0 ms at **p99**, and brings the demo frame (storm step plus coast/ocean texture update) within the 3.0 ratio ceiling, with the storm fields bit-identical.

## Key Decisions

- **Gate on p99 with `FramePacingStats`, the way `river_256x256_step` and `hundred_animals_step` do**, because the stutter in demo-health is a tail problem a median cannot see. Changing the statistic is part of this concern: it is how the per-step budget gets measured.
- **Re-measure first.** The shared sqrt fallback fix (commit 38bf9a5d) may already have moved the plain build. Record a browser baseline for `hurricanes` and `hurricanes_simd`, plus native p50/p99, before any code change.
- **Split the demo frame into stages**: the `Storm::step` grid updates (wind, pressure, rain rate, cloud coverage in `storm.rs` / `rainbands_grid.rs`), surge (`surge.rs`), and the bridge's texture rebuilds (`ocean_textures.rs`, `coast_scene.rs`). Fix the stage that holds the tail. A texture that is re-uploaded every frame although its source field did not change is the first thing to rule out, as the frozen-lake and earthquake perf plans found.
- **Bit-identical storm fields and readouts** for a fixed seed over 600 steps are the invariant.

## Implementation

### 1. p99 gate and stage timings

**File**: `crates/simbiguity-hurricanes/tests/acceptance.rs`

Rewrite `storm_256x256_step` to record 120 steps with `FramePacingStats::record` and `check_budget(2.0, true, …)`. Add `storm_frame_stage_timings` in `crates/simbiguity-hurricanes-wasm/src/tests.rs` for the bridge frame. Register the first in `crates/simbiguity-hurricanes/timing-inventory.toml`. The wasm crate has no timing inventory yet, so create one for the second, following `crates/simbiguity-locomotion-wasm/timing-inventory.toml`.

### 2. Fix the dominant stage

**Files**: `crates/simbiguity-hurricanes/src/storm.rs`, `crates/simbiguity-hurricanes/src/rainbands_grid.rs`, `crates/simbiguity-hurricanes-wasm/src/ocean_textures.rs`

Apply what the measurement shows: skip unchanged texture rebuilds, hoist per-cell radial distance and angle tables that are fixed while the storm centre is still within a cell, and reuse scratch grids so a step allocates nothing.

### 3. Tighten the browser ceilings

**File**: `site/bench-budget.txt`

Lower `hurricanes` and `hurricanes_simd` to the re-measured value plus the file's usual headroom, aiming for 3.0.

## Reused existing code

- `Storm`, `StormConfig`, `StormEnvironment` from `crates/simbiguity-hurricanes/src/storm.rs` / `crates/simbiguity-hurricanes/src/storm_types.rs`
- `FramePacingStats::record` / `check_budget` from `simbiguity-core` timing, as used by `hundred_animals_step` in `crates/simbiguity-locomotion/tests/acceptance.rs`
- The existing `storm_snapshot_bit_exact` determinism check in `crates/simbiguity-hurricanes/tests/acceptance.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `storm_256x256_step` | ≤ 2.0 | — | target | ms **p99** over 120 steps (was a median of 21) |
| `storm_frame_stage_timings` | ≤ 4.0 | — | advisory | ms p99, storm step + texture update for one demo frame |
| `hurricanes_browser_ratio` | ≤ 3.0 | — | target | scalar ceiling was 5.5 |
| `hurricanes_simd_browser_ratio` | ≤ 3.0 | — | target | SIMD ceiling was 4.5 |
| `storm_fields_bit_identical_after_600_steps` | 0 | 0 | target | differing field bits, before vs after |
| `hurricanes_interaction_p95_ms` | ≤ 18 | — | advisory | demo-health p95 on the reference Mac (was 23) |

## Scenarios to Demonstrate

- Hurricanes demo, a Category 4 storm making landfall: the same eyewall, rain bands and surge, with no periodic hitch while orbiting.
- The status page's hurricanes row showing the tightened ratio.