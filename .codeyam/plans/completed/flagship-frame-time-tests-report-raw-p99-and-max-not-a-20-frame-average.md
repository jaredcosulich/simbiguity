---
title: "Flagship frame-time tests report raw p99 and max, not a 20-frame average"
mode: backend
createdAt: "2026-12-11T17:00:00Z"
source: manual
dependsOn: ["real-time-budgets-run-every-time-a-serial-realtime-budget-step-in-ci-and-the-editor"]
---

## Summary

`CLAUDE.md` asks for 60 fps with a measured p99 and no pops or jitter. Two tests in `crates/simbiguity-render-wasm/src/flagship.rs` check the average CPU time to encode 20 frames at 1440p against 16.7 ms: `flagship_room_frame_time` and `flagship_room_frame_time_with_new_props`. An average hides exactly the hitches the budget exists to catch.

The House of Ambiguity fixed the same problem in its `crossing_a_doorway_does_not_hitch` (house commit `fffa6ce`). It found a 43.9 ms frame the averaged test had hidden.

## Implementation

**File**: `crates/simbiguity-render-wasm/src/flagship.rs`
**File**: a small shared helper, for example `FramePacingStats` in `simbiguity-core` behind `std`, or in the test module, so the walk and house views can reuse it

1. Time each frame separately over a realistic sequence: a slow look-around plus a preset change, at least 120 frames, with no warm-up beyond one frame and no averaging or minimum across passes.
2. Assert the raw max ≤ 16.7 ms and the p99 ≤ 16.7 ms. Report the median too.
3. Make the test name and its `///` say what is measured: CPU stepping plus frame encoding. GPU time is not measured here.
4. If a real hitch appears, fix it, as the house did, rather than loosening the test.
5. Apply the same to any other view's frame-time test that averages, such as walk and house. List the ones changed in the commit.

## Rules

- No averaging, per-slot minimum or per-leg normalisation.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flagship_room_frame_max` | ≤ 16.7 ms | — | required | raw max over the scripted sequence at 1440p |
| `flagship_room_frame_p99` | ≤ 16.7 ms | — | required | raw p99 over the same frames |
| `averaged_frame_time_tests` | 0 | exact | required | frame-time tests in the workspace that assert on an average |
