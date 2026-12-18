---
title: "perf -- Smooth input in the walkable demos: one redraw per animation frame and one GPU frame in flight"
mode: ui
createdAt: "2026-12-18T23:12:38Z"
prefix: "perf"
source: manual
---

## Summary

Looking around the Flagship Period Room with the mouse feels laggy and piles up frames. Mouse-look (`bindPointerLook` → `drawSync` in `site/demos/flagship-room/demo.js`) renders a full frame synchronously on every pointer event, and so do the lamp-dimmer and carry-box sliders (`onLampDimmer`/`onCarryBox` in `baked.js`). Pointer events can fire faster than the display refreshes, so the GPU queue backs up and input lag grows. Separately, `WebGPUExecutor.executePaced` awaits `device.queue.onSubmittedWorkDone()` after every frame. The CPU therefore cannot prepare frame N+1 while the GPU draws frame N, and frame time becomes CPU time plus GPU time instead of whichever is larger. This plan makes all redraws frame-paced and lets the CPU and GPU overlap.

## Key Decisions

- **One redraw per animation frame.** Input handlers update state (`view.look`, light mixing) immediately but only mark the view dirty. A single `requestAnimationFrame` callback draws once. This applies to pointer look, sliders, `hashchange`, `ResizeObserver` and the walk/breeze loop, which already uses rAF through `createFlagshipLoop` and should go through the same scheduler.
- **Accumulate look deltas between frames** so fast mouse motion is not lost.
- **Allow one frame in flight, not zero.** `executePaced` awaits completion of frame N−1, not frame N. Ordering stays deterministic, and only presentation timing changes.
- **Keep `drawSync` for tests and deep-link captures**: `__simbiguityStepFrame` and `warmUpscalerHistory`.
- **Share it.** Put the scheduler in `site/js/` so the other walkable demos (foyer, camera and others that use the same `drawOrExplain` pattern) can adopt it.

## Implementation

### 1. Frame scheduler

**New file**: `site/js/frame-scheduler.js`

Add `createFrameScheduler({ draw, raf })` with `requestRedraw()` and a coalescing flag, unit-tested in Node with a fake rAF.

### 2. Flagship wiring

**File**: `site/demos/flagship-room/demo.js`

Route `bindPointerLook`, the slider handlers and `ResizeObserver` through `requestRedraw` instead of `drawSync` or `draw`. `createDrawQueue` becomes a thin wrapper over the scheduler.

**File**: `site/demos/flagship-room/baked.js`

`onLampDimmer` and `onCarryBox` call the scheduler. `onSceneRefit` (the RT GI refit) is also coalesced, at most once per frame.

### 3. One frame in flight

**File**: `site/js/webgpu-executor.js`

`executePaced` submits frame N, then awaits the previous frame's `onSubmittedWorkDone` promise.

### 4. Other walkable demos

Apply the scheduler wherever `drawSync` is called from pointer or input handlers (grep `drawSync` under `site/demos/`).

## Reused existing code

- `createFlagshipLoop` in `site/demos/flagship-room/loop.js`, which already injects `raf` and `now` for tests
- `createDrawQueue` in `site/demos/flagship-room/demo.js`
- `drawOrExplain` and `drawOrExplainPaced` in `site/demos/camera/unsupported.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `frame_scheduler_coalesces_many_requests_into_one_draw_per_frame` | 1 | 0 | required | 50 `requestRedraw` calls before one rAF tick produce 1 draw |
| `pointer_look_accumulates_deltas_across_coalesced_events` | 0 | 1e-12 | required | summed yaw equals the sum of the event deltas |
| `executepaced_keeps_at_most_one_frame_in_flight` | ≤ 1 | — | target | fake device queue |
| `flagship_realism_flip_unchanged` | ≤ 0.01 | — | target | FLIP of the default flagship view against the pre-change capture: speed must not cost realism |

## Scenarios to Demonstrate

- Fast mouse-look in the flagship room stays responsive with no backlog after you stop moving.
- Dragging the lamp dimmer quickly updates smoothly.
- The deep-link capture (`#scale=0.67`) still produces an identical image.
- Walking with the breeze on still animates every frame.