---
title: "perf -- Walking stays sharp: the quality governor judges walking by walking frames, steps one rung at a time and climbs back"
mode: ui
createdAt: "2026-12-21T20:06:41Z"
prefix: "perf"
order: 2
source: manual
---

## Summary

As soon as you start walking in the Flagship Period Room, the picture turns soft and blurry and stays that way until you stop. This was measured on 2026-12-21 at v0.5.0 (WebGPU, Apple Metal): within one frame of pressing `W`, the HUD went from "Full (RT GI), 85 %" to "Probe GI, 50 %". It then held 50 % render scale and probe GI for the whole walk, even though walking frames took only **1.4–3 ms** against a 16.7 ms budget.

The quality ladder in `crates/simbiguity-render-wasm/src/flagship/governor.rs` causes this. The first "moving" frame it scores is the last still frame, a full-quality ray-traced frame at about 165 ms. That frame reads as a huge overload and demotes several rungs at once. After that, `step_moving_calm` deliberately holds Probe GI for the rest of the walk ("so walking never oscillates back into slow RT GI"). So the governor never spends the frame time that is free while you move. This plan makes the governor judge walking by walking frames, step one rung at a time, and climb back when there is headroom.

## Key Decisions

- **Score only frames rendered while moving.** Discard the first `N` frames after a still→moving transition. Better still, score each frame against its own rung's expected cost, so the slow converging still frame never counts as a walking overload.
- **Demote one rung at a time, with hysteresis**, rather than collapsing to the floor. Promote back after `WALK_PROMOTE_CALM_FRAMES` calm frames on every rung, including ProbeGi → ray-traced GI. Prevent oscillation with a widening hold time after each demotion, not with a permanent hold.
- **Put a floor on render scale while walking:** 0.75, not 0.5. Below that, the temporal upscaler cannot hide the loss (see the TAA sharpness plan). Spend GI scale and samples before render scale. Sharpness is what people notice first; bounce-light detail is secondary.
- **Keep the ladder deterministic.** The existing `quality_ladder_is_deterministic` and `quality_ladder_backs_off_in_order` tests stay, updated for the new order.

## Implementation

### 1. Ignore transition frames and score against the rung's cost

**File**: `crates/simbiguity-render-wasm/src/flagship/governor.rs`

`QualityLadder::step` tracks frames since the motion state changed. `step_moving_overload` ignores the transition window and demotes at most one rung per `DEMOTE_OVERLOAD_FRAMES`.

### 2. Climb back while walking

**File**: `crates/simbiguity-render-wasm/src/flagship/governor.rs`

`step_moving_calm` promotes out of ProbeGi, with a hold timer that doubles after each re-demotion and is capped.

### 3. Floor the render scale and reorder the rungs

**File**: `crates/simbiguity-render-wasm/src/flagship/governor.rs`

Add a walking render-scale floor of 0.75 and lower GI scale/samples before render scale. Update `PROBE_WALK_MAX_SCALE` to match.

## Reused existing code

- `QualityLadder`, `QualityRung` and `RenderScaleGovernor` in `crates/simbiguity-render-wasm/src/flagship/governor.rs` and `crates/simbiguity-render/src/taa.rs`
- The existing ladder tests in `governor.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `ladder_ignores_still_frame_at_walk_start` | 0 | 0 | required | one 165 ms frame then 3 ms moving frames: no demotion |
| `ladder_demotes_one_rung_per_window` | 1 | 0 | required | rungs dropped per overload window |
| `ladder_promotes_out_of_probe_gi_while_walking` | 0 | 0 | required | calm walking frames return to RT GI |
| `walking_render_scale_floor` | ≥ 0.75 | — | target | minimum render scale while moving |
| `flagship_walk_render_scale_p50` | ≥ 0.85 | — | advisory | reference Mac, scripted walk |

## Scenarios to Demonstrate

- Start walking from a converged still view: the image stays at full render scale and RT GI when frames are cheap.
- A deliberately slowed GPU (`--slow-demo`): one rung at a time, scale never below 0.75 while walking.
- Stop walking: quality climbs back to full within a second.