---
title: "perf -- Input to screen in one or two frames: measured key and mouse latency for walk and the flagship room, input sampled after the GPU slot frees, step and draw in one rAF"
mode: ui
createdAt: "2026-12-21T21:20:26Z"
prefix: "perf"
order: 28
source: manual
---

## Summary

When you press W or drag to look around, the picture should change on the very next frame. Right now nobody measures how long that takes, and in the Flagship Period Room it takes at least one extra frame. This plan does three things. It measures input-to-screen latency in both walkable demos (`walk` and `flagship-room`): the time from a key press or mouse move to the frame that shows its effect. It publishes those numbers on the status page next to the flagship scorecard. It also removes the two avoidable delays in the flagship room. The walk loop currently steps the camera in one animation frame and draws it in the next. The worker currently encodes the frame from input sampled *before* it waits for the previous GPU frame to finish. After the change, the flagship room should feel one to two frames snappier, and the picture should be the same pixel for pixel.

## Key Decisions

- **What the latency number is.** Latency is measured per input, from `event.timeStamp` (the browser's input timestamp, on the `performance.now` clock) to the estimated presentation of the first frame whose commands were built after that input was consumed. Neither WebGPU nor WebGL2 canvases offer presentation feedback in JS (`requestVideoFrameCallback` is for `<video>` only), so the in-page estimate is: GPU-done time (`onSubmittedWorkDone` on WebGPU, a polled `fenceSync` on WebGL2), snapped up to the next rAF vsync, plus one refresh interval for the compositor. This in-page estimate is the number we publish and gate on (`target`).
- **The in-page estimate is checked against a ground truth.** `scripts/browser-bench/latency.js` can run a pixel-change detector (`--latency-truth`). It starts CDP `Page.startScreencast`, dispatches inputs through CDP `Input.dispatchMouseEvent` / `dispatchKeyEvent` with known timestamps, and finds the first screencast frame whose centre crop differs from the previous frame by more than a threshold. Screencast timestamps are epoch seconds and are aligned to page time through `performance.timeOrigin`. This truth is `advisory`. It runs on the reference Mac only, because the screencast's own encode delay is roughly constant and is reported, not hidden.
- **Inputs are spaced and seeded.** The bench sends 40 discrete inputs per demo, 250 ms apart plus a seeded jitter (a small xorshift in the script, no `Math.random`). Inputs therefore land at every phase of the vsync interval, and the p50/p95 describe what users actually see, not a lucky phase.
- **Sample input at the latest moment.** In the flagship room, `createDrawQueue`'s `renderFrame` calls `view.frame(w, h)` (the worker RPC that encodes commands from the current camera) and only then calls `executePaced`, which awaits the previous frame's `onSubmittedWorkDone`. During that wait the encoded camera goes stale by up to one GPU frame. The fix is to wait for the in-flight slot first and request the worker frame second. The one-frame-in-flight rule from the completed smooth-input plan stays exactly as it is.
- **Step and draw in the same animation frame.** `createFlagshipLoop`'s `tick` steps the view (`view.step`) and calls `draw: requestRedraw`. `createFrameScheduler.requestRedraw` then schedules a *new* rAF, so every walking frame is shown one vsync later than it could be. The fix makes the loop step a `beforeDraw` hook of the scheduler's own flush, so stepping and drawing happen in one rAF callback.
- **Determinism and realism are untouched.** Only *when* frames are encoded and submitted changes. What they contain does not. The fixed-step simulation and the deep-link path (`drawSync`, `__simbiguityStepFrame`) are not modified, so the deep-link capture must be bit-identical.
- **Measurement logic in JS is acceptable here.** The tracker is bench and probe instrumentation, like `FramePacer`. No rendering logic moves into JS.
- **Follow-ups, out of scope:**
  - Adopting the tracker in the other 3D demos once the "WebGPU for every 3D demo" plan lands.
  - Moving the walk demo from `exec.execute` to `executePaced`, so WebGL2 GPU-bound frames cannot queue up.
  - A latency row in the per-release history from the "speed and realism by release" plan.
  - Predictive look, which would extrapolate pointer motion to the expected present time. This is only worth doing if latency stays above target after this plan.

## Implementation

### 1. Input latency tracker

**New file**: `site/js/input-latency.js`

Add `createInputLatencyTracker({ now, refreshMs })`, which provides:
- `noteInput(event)` stores `{ seq, t: event.timeStamp, kind }` for keydown, pointerdown and pointermove; pointermoves between frames coalesce to the oldest.
- `consume()` is called at the exact moment a frame's state is sampled. It returns a token holding all inputs pending since the last consume.
- `gpuDone(token, tDone)` marks when the GPU finished that frame.
- `vsync(ts)` is fed from rAF and snaps `tDone` to the next vsync, then adds one `refreshMs`.
- `stats()` returns `{ count, p50, p95, p99, max, byKind }`.

Per-input latencies go into a `FrameHistogram` (reused from `site/js/frame-pacer.js`) with a 200 ms range. Add `publishLatencyProbe(tracker)`, which sets `window.__inputLatency` the same way `publishPacerProbe` sets `window.__pacer`. Unit tests go in `site/js/input-latency.test.js` and use fake clocks.

### 2. Latest-moment sampling and a GPU-done hook in the WebGPU pacer

**File**: `site/js/wgpu-pace.js`

Split `createWgpuFramePacer` so it exposes:
- `whenSlotFree()`, which resolves once the previous frame's `onSubmittedWorkDone` has settled;
- `submit(words, onDone)`, which runs the frame and calls `onDone(now)` when this frame's work completes.

`executePaced` becomes `await whenSlotFree(); submit(words)`. Its behaviour and its `false`-on-superseded contract are unchanged.

**File**: `site/js/webgpu-executor.js`

Expose `whenSlotFree()` and `submitPaced(words, onDone)` next to `executePaced`.

**File**: `site/demos/camera/unsupported.js`

`drawOrExplainPaced` accepts an optional `sample` callback and runs it after `exec.whenSlotFree?.()`. On executors without that method, the order falls back to the current one.

### 3. Flagship: sample after the slot frees, step and draw in one rAF

**File**: `site/demos/flagship-room/draw-queue.js`

`renderFrame` awaits the slot, calls the tracker's new consume step (from change 1) and then `view.frame(w, h)`, and submits with an `onDone` callback that reports the tracker's GPU-done time.

**File**: `site/demos/flagship-room/loop.js`

`createFlagshipLoop` gets `requestFrame(stepHook)`, which is wired to `requestRedraw(beforeDraw)`. Walking and breeze ticks register their `view.step` as the frame's `beforeDraw` hook, so one rAF both steps and draws. The loop no longer calls `raf(tick)` *and* `requestRedraw`.

**File**: `site/demos/flagship-room/controls.js`

`bindPointerLook` and `bindWalkKeys` pass each event to the tracker's new `noteInput` (from change 1).

### 4. Walk demo wiring

**Files**: `site/demos/walk/demo.js`, `site/demos/walk/runner.js`, `site/demos/walk/look.js`

- `bindLook` and the canvas `keydown` handler call `noteInput`.
- `createWalkLoop`'s `tick` feeds `tracker.vsync(now)` and calls `consume()` immediately before `walk.frame(w, h)` inside `draw`.
- After `exec.execute`, a GPU-done callback is attached. On WebGPU it uses `device.queue.onSubmittedWorkDone`. On WebGL2 it uses a `fenceSync` polled each rAF, through a small `glFenceDone` helper added to `site/js/gl-pace.js`.

### 5. Latency bench

**New file**: `scripts/browser-bench/latency.js`

`measureInputLatency(browser, port, demo, opts)`:
- launches through `launchRealGpuBrowser` at `WALK_VIEWPORT` (1440×900 @ DPR 2);
- waits for `data-ready`, then sends 40 seeded-jitter inputs: 20 `KeyW` taps and 20 short pointer drags;
- reads `window.__inputLatency.stats()`;
- with `--latency-truth`, runs the screencast pixel-change detector and reports `truthP50Ms`, `truthP95Ms` and the mean offset from the in-page estimate.

It refuses software adapters through `isSoftwareAdapterDescription`, as the walk bench does. Pure helpers (seeded schedule, crop diff, clock alignment) are unit-tested in `scripts/browser-bench/latency.test.js`.

**File**: `scripts/browser-bench/args.js`

Add `--latency <demo,...>` and `--latency-truth`.

**File**: `scripts/browser-bench-runner.js`

Run the bench under `withChromiumLock("exclusive")` and write `site/status/input-latency.json` with `{ schemaVersion, commit, recordedAt, adapter, demos: { walk, "flagship-room" } }`.

### 6. Publish on the status page

**New file**: `site/status/latency-section.js`

Render a small "Input to screen" table: p50, p95 and max per demo, the target, the truth offset when present, and the frames-at-refresh equivalent (p95 ÷ `refreshMs`). Use the same validation style as `site/status/scorecard-data.js`. Test it in `site/status/latency-section.test.js`.

**File**: `site/status/status.js`

Import and render the section next to `renderFlagshipScorecard`.

## Reused existing code

- `createFrameScheduler` (`site/js/frame-scheduler.js`): `beforeDraw` hooks already run inside the flush, which is the mechanism for stepping and drawing in one rAF.
- `createWgpuFramePacer` (`site/js/wgpu-pace.js`) and the one-frame-in-flight rule from the completed plan `perf--smooth-input-in-the-walkable-demos-one-redraw-per-animation-frame-and-one-gpu-frame-in-flight`.
- `createDrawQueue` (`site/demos/flagship-room/draw-queue.js`), `createFlagshipLoop` (`site/demos/flagship-room/loop.js`), `bindPointerLook` / `bindWalkKeys` (`site/demos/flagship-room/controls.js`), `createWalkLoop` (`site/demos/walk/runner.js`), `bindLook` (`site/demos/walk/look.js`).
- `FrameHistogram`, `summarizeHistogram` and `publishPacerProbe` (`site/js/frame-pacer.js`).
- `launchRealGpuBrowser`, `WALK_VIEWPORT` and `performScriptedWalk`'s input style (`scripts/browser-bench/walk.js`); `isSoftwareAdapterDescription` (`scripts/browser-bench/scorecard.js`); `withChromiumLock`; `startStaticServer`; `summarizeSamples` (`scripts/browser-bench/stats.js`).
- The status-page section pattern of `site/status/scorecard-section.js` / `site/status/scorecard-data.js`.
- Builds on the queued `perf--walking-stays-sharp-the-quality-governor-judges-walking-by-walking-frames-steps-one-rung-at-a-time-and-climbs-back`, without depending on it. A governor that keeps walking frames cheap is what lets the flagship hit its latency target.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `input_latency_tracker_measures_event_to_estimated_present` | 33.4 | 1e-9 | required | Fake clock: input at 0, consumed at 2, GPU done at 10, vsyncs every 16.7 → snapped to 16.7 + 16.7 refresh = 33.4 ms |
| `input_latency_tracker_attributes_coalesced_moves_to_first_consuming_frame` | 1 | 0 | required | 5 pointermoves between frames give 1 latency sample, timed from the oldest move |
| `wgpu_pacer_samples_input_after_previous_frame_completes` | 1 | 0 | required | Fake queue: the `sample` callback runs strictly after frame N−1's `onSubmittedWorkDone` resolves (order index check) |
| `wgpu_pacer_keeps_at_most_one_frame_in_flight` | ≤ 1 | 0 | required | The regression guard from the smooth-input plan still holds after the split |
| `flagship_loop_steps_and_draws_in_the_same_animation_frame` | 1 | 0 | required | One fake rAF tick while walking produces exactly 1 `view.step` and 1 draw (before: the draw landed on the next tick) |
| `latency_schedule_is_seeded_and_covers_every_vsync_phase` | 1 | 0 | required | Same seed gives an identical schedule; input phases mod 16.7 ms fill all 4 quarter-buckets |
| `walk_input_to_present_p95_ms` | ≤ 33.4 | — | target | Real GPU, reference Mac, 40 inputs: two refreshes at 60 Hz |
| `flagship_input_to_present_p95_ms` | ≤ 50 | — | target | Real GPU, default walk mode under the governor, three refreshes at 60 Hz. Gives the before/after delta in frames |
| `flagship_input_to_present_improves_by_at_least_one_frame` | ≥ 16.7 | — | advisory | p50 before minus p50 after, same machine, same run |
| `latency_truth_agrees_with_in_page_estimate` | ≤ 8.4 | — | advisory | \|truth p50 − estimate p50 − screencast offset\| ≤ half a refresh |
| `flagship_realism_flip_unchanged` | ≤ 0.01 | — | target | Realism guard: FLIP of the default flagship deep-link view against the pre-change capture |
| `flagship_deep_link_capture_bit_identical` | 0 | 0 | target | Byte diff of `#scale=0.67` capture via `drawSync`, which this plan does not touch |
| `flagship_walk_fps_not_reduced` | ≥ 0.95 | — | target | Speed guard: walkFps after ÷ before from the `--walk 10` scorecard, so lower latency does not cost throughput |
| `walk_frame_interval_p95_ms` | ≤ 16.8 | — | target | Speed guard: the survey's idle p95 for `walk` (16.7 ms) is kept |

## Scenarios to Demonstrate

- The status page shows an "Input to screen" section with `walk` and `flagship-room` rows (p50 / p95 / max in ms and in frames), read from `site/status/input-latency.json`.
- In the flagship room, holding W shows the camera moving on the first frame after the key goes down, and the readout of `window.__inputLatency.stats()` drops by about one frame compared with the pre-change build.
- Dragging to look in the flagship room stops the instant the mouse stops, with no trailing frames.
- The walk demo's latency is shown with its p95 at or below 33.4 ms on the reference Mac.
- The `#scale=0.67` deep-link capture of the flagship room is unchanged.