---
title: "perf -- A gaits paddock frame steps and encodes in 8 ms and the demo's browser ratio drops from 25 to 8"
mode: backend
createdAt: "2026-12-30T21:03:21Z"
prefix: "perf"
source: manual
---

## Summary

The gaits demo (photoreal horse, human and dog in a grassy paddock) has the loosest browser frame-cost ceiling of any non-fluid 3D demo except the sea and the caustics. `site/bench-budget.txt` allows `max_ratio gaits 25.0` and `gaits_simd 20.0` (demo cost divided by the same-page WASM reference work loop), against the 3.0 most demos meet. On the reference Mac, `site/status/demo-health.json` records gaits at p50 16.7 ms but p95 23 ms: the frame rate is held at 60 fps, with periodic misses. The native gate, `gaits_paddock_frame_pacing` in `crates/simbiguity-locomotion-wasm/src/lib.rs`, only asks for the whole step plus 2560×1440 encode with 30,000 grass blades to fit inside 16.7 ms p99, which is the entire frame. This plan measures where a paddock frame goes and brings it to a budget that leaves room for the GPU. The picture and the gait physics must stay bit-identical.

## Key Decisions

- **Measure before changing code.** The shared `simbiguity-math` sqrt fallback fix (commit 38bf9a5d, which cut the plain-wasm weather ratio from 35.8 to about 6) may already have moved gaits, since the spring-mass legs, IK and grass sway are sqrt-heavy. Re-run the browser bench for `gaits` scalar and SIMD first, and record the baseline in the journal. If the ceiling can be tightened with no code change, tighten it and stop.
- **Split the frame into stages** in a native timing test: the four `FIXED_DT = 1/240` locomotion substeps (`PaddockView::step_fixed`), the chase camera, `pose()`, the dust puffs (`paddock_dust.rs`), and `encode()` with its grass and terrain words. Fix whichever stage holds most of the cost. Likely candidates to check first: grass blades re-encoded every frame although only their sway phase changes, and terrain rebuilds (`rebuild_terrain_at`) firing on a frame where nothing crossed a tile.
- **Bit-identical output is the invariant.** The paddock's command-word stream for a fixed seed over 600 frames must hash the same before and after. `determinism.rs` fingerprints only the bare `Animal`, so add a paddock hash test (`gaits_paddock_deterministic`) and record its baseline before changing anything. A speed-up that changes pixels or footfalls is rejected.
- Budgets are `target` and `advisory`: wall-clock rows never block.

## Implementation

### 1. Stage timings

**File**: `crates/simbiguity-locomotion-wasm/src/lib.rs`

Add `gaits_paddock_stage_timings` beside `gaits_paddock_frame_pacing` (same view, gallop at 8.8 m/s, 30,000 blades), printing p50/p99 per stage, plus `gaits_paddock_deterministic` (hash of 600 frames of `encode` words for seed 42). Register the timing test in `crates/simbiguity-locomotion-wasm/timing-inventory.toml`.

### 2. Fix the dominant stage

**File**: `crates/simbiguity-locomotion-wasm/src/paddock.rs` (and the stage's own file: `crates/simbiguity-locomotion-wasm/src/paddock_dust.rs`, `crates/simbiguity-locomotion-wasm/src/paddock_terrain.rs` or `crates/simbiguity-locomotion-wasm/src/paddock_pose.rs`)

Apply the fix the measurement points to: cache unchanged encode segments behind `mesh_version`, skip unchanged terrain rebuilds, and reuse scratch buffers so a frame allocates nothing.

### 3. Tighten the gates

**Files**: `site/bench-budget.txt`, `crates/simbiguity-locomotion-wasm/src/lib.rs`

Lower `max_ratio gaits` and `gaits_simd` to the re-measured value plus the same headroom the file uses elsewhere, and lower `gaits_paddock_frame_pacing`'s `BUDGET_MS` from 16.7 to the new native target.

## Reused existing code

- `PaddockView::with_options`, `PaddockView::advance`, `PaddockView::encode`, `PaddockView::mesh_version` from `crates/simbiguity-locomotion-wasm/src/paddock.rs`
- `FramePacingStats::record` / `check_budget` from `simbiguity-core` timing, as used in `gaits_paddock_frame_pacing`
- The stage-timing precedent `weather_tick_and_encode_stage_timings` in `crates/simbiguity-render-wasm/src/weather_view.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gaits_paddock_frame_pacing` | ≤ 8.0 | — | target | ms p99 native, step + 2560×1440 encode (was a 16.7 budget) |
| `gaits_paddock_stage_timings` | ≤ 4.0 | — | advisory | ms p99 of the largest single stage |
| `gaits_paddock_deterministic` | 0 | 0 | target | differing command-word hashes over 600 frames, before vs after |
| `gaits_browser_ratio` | ≤ 8.0 | — | target | browser bench scalar ratio (ceiling was 25.0) |
| `gaits_simd_browser_ratio` | ≤ 6.0 | — | target | browser bench SIMD ratio (ceiling was 20.0) |
| `gaits_interaction_p95_ms` | ≤ 18 | — | advisory | demo-health p95 on the reference Mac (was 23) |

## Scenarios to Demonstrate

- Gaits demo, horse galloping with follow camera: the same picture as before, with the status page's gaits row showing the lower ratio.
- Dog trotting across a terrain boundary: no frame spike when the terrain tile changes.