---
title: "perf -- Fix the visibly broken demo pages: analogies blank panel, circuit-lab readouts, physics page, sandbox, thermal dt and frame-pacer errors"
mode: ui
createdAt: "2026-12-21T21:03:25Z"
prefix: "perf"
order: 7
source: manual
---

## Summary

The 2026-12-21 survey of all demos on a real GPU found visibly broken pages and uncaught page errors:

- **analogies**: the Mass-Spring panel renders blank (an empty dark rectangle); only the RLC board shows.
- **circuit-lab**: the "Readouts" box prints `[object Object]`.
- **physics**: an unstyled legacy page whose canvas is almost empty and whose status line reads "FPS: 13".
- **sandbox**: the canvas shows one part on a grey board, with an empty Palette and Inspector.
- **chemistry** and **flames**: an uncaught `invalid parameter: seconds to advance`, thrown by `validate_seconds` in `crates/simbiguity-thermal-wasm/src/view.rs`. Probably a negative or NaN `dt` on the first frame.
- **smoothness**: an uncaught `gpuTimer.poll is not a function`. `site/js/frame-pacer.js` calls `gpuTimer.poll()` on an executor timer that has no `poll`.
- **acoustics**: a 404 for a missing resource.

Each one is small, but together they make the site look unfinished.

## Key Decisions

- **One plan, because every item is a small "page visibly broken" fix in a demo's own files.** Each fix gets a regression test next to the demo.
- **physics is restyled onto the shared demo page layout** (header, panel and canvas sizing) like the other demos, not just patched.
- **The thermal `dt` guard is fixed at the caller.** Clamp the first-frame `dt` to ≥ 0 in the JS loop. `validate_seconds` stays strict, because it is correct.

## Implementation

### 1. analogies blank panel

**File**: `site/demos/analogies/loop.js`

Find out why the mass-spring view never draws (canvas sizing, or the loop never scheduling that view), and fix it.

### 2. circuit-lab readouts

**File**: `site/demos/circuit-lab/lab.js`

Format the readout object into labelled values.

### 3. physics page

**File**: `site/demos/physics/index.html`

Move it to the shared layout, and fix the canvas size and camera so the scene fills the view.

### 4. sandbox empty state

**File**: `site/demos/sandbox/sandbox.js`

Populate the palette, and frame the camera on the board.

### 5. thermal dt and gpuTimer

**File**: `site/js/frame-pacer.js`

Guard `gpuTimer.poll` with a `typeof` check. In `site/demos/chemistry/demo.js` and `site/demos/flames/demo.js`, clamp the first `dt`.

### 6. acoustics 404

**File**: `site/demos/acoustics/demo.js`

Find the missing URL, and either ship the asset or drop the request.

## Reused existing code

- `validate_seconds` in `crates/simbiguity-thermal-wasm/src/view.rs`
- `startFrameLoop` options (`gpuTimer`) in `site/js/frame-pacer.js`

## Reproduction Test

The frame pacer calls `poll()` on a GPU timer that only provides `busy()`.

**Target**: `site/js/frame-pacer.test.js`, run with `codeyam-editor editor refresh-tests --test frame_pacer_tolerates_timer_without_poll`.

```js
// A GPU timer without poll() (the WebGPU executor's) must not crash the pacer.
it("frame_pacer_tolerates_timer_without_poll", () => {
  const timer = { busy: () => false };
  assert.doesNotThrow(() => runOnePacedFrame({ gpuTimer: timer }));
});
```

Status: PROPOSED — confirm red at execution. Expected failure: `TypeError: gpuTimer.poll is not a function`. The `runOnePacedFrame` helper is to be written next to the existing pacer tests.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `frame_pacer_tolerates_timer_without_poll` | 0 | 0 | required | throws |
| `circuit_lab_readouts_are_formatted` | 0 | 0 | required | occurrences of `[object Object]` |
| `analogies_mass_spring_view_draws` | ≥ 1 | — | target | draw calls on the mass-spring canvas in the first frame |
| `demo_page_errors_total` | 0 | 0 | target | uncaught page errors across the sweep |

## Scenarios to Demonstrate

- analogies: both panels animate side by side.
- circuit-lab: readouts show volts and amps.
- physics: a styled page with the pendulum filling the view.
- chemistry, flames and smoothness: open with no console errors.