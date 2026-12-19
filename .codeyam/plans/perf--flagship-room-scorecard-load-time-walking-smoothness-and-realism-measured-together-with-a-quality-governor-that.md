---
title: "perf -- Flagship room scorecard: load time, walking smoothness and realism measured together, with a quality governor that spends spare frame time on realism"
mode: ui
createdAt: "2026-12-18T23:12:25Z"
prefix: "perf"
source: manual
---

## Summary

The Flagship Period Room has to be fast to load, smooth to walk around and hyper-realistic, all at once. Today nothing measures those three together. The realism board scores images, and the browser bench (`scripts/browser-bench-runner.js`) times WASM steps, but nothing reports time to first picture, frame time while walking and realism for the same build side by side. Without that, each speed plan can quietly trade away realism, and each realism plan can quietly cost speed. This plan adds a single flagship scorecard that measures all three and is published on the status page. It also adds an adaptive quality governor: when the frame has time to spare, it spends that time on realism (native GI, more GI samples, higher render scale), and when the frame is over budget, it backs those off first. The aim is 60 fps while walking and maximum fidelity when standing still.

## Key Decisions

- **One scorecard with three axes**, recorded per build in `site/status/`:
  - **load:** time to first picture and time to interactive (`dataset.ready`)
  - **usability:** frame time (p50/p95) over a scripted 10 s walk, with the breeze on, at 1440×900
  - **realism:** FLIP against the path-traced reference, from the existing realism board

  A change that improves one axis while regressing another past its tolerance fails the scorecard.
- **Reuse the existing headless-Chromium bench** (`scripts/browser-bench-runner.js`) and add a scripted walk mode. Playwright is installed globally on the dev Mac, not in the repo, which stays free of npm dependencies. Run the bench with `NODE_PATH=$(npm root -g)`. The existing bench forces SwiftShader and times only the WASM encode (flagship encode p50 is 2.3 ms there), so it could not see the real problem. **The walk mode must run on the real GPU.** It launches Playwright with `channel: "chrome"` (the installed Chrome), headless with WebGPU enabled, at 1440×900 and DPR 2. It waits for `dataset.ready`, holds the walk key for the walk duration while recording rAF intervals, does a mouse-look burst, and reads the page's own frame-time readout. It records the adapter description and refuses to report usability numbers from SwiftShader. A scratch script built this way produced the baseline below.
- **Measured baseline (2026-12-19, reference Mac, WebGPU on Apple Metal).** Default URL: 36.5 s to ready, 645 ms page frame-time readout, about 27 fps walking with hitches up to 1.6 s. `?gi=probes`: 2.1 s to ready, 39 ms readout, 58 fps walking (p95 16.8 ms). Ray-traced GI is the dominant cost; see the GI plan.
- **The quality governor spends spare time on realism.** It extends the existing dynamic render-scale governor (`look.governor` in the flagship view, fed by `reportFrameMs`) into a small ladder, in order: render scale → GI scale → GI samples/amortisation → shadow-cascade resolution → **probe GI instead of ray-traced GI**. The last rung is the safety net. If ray-traced GI still cannot fit the walking budget after the cheaper rungs, the governor switches to the probe GI path that `?gi=probes` uses today. It switches back to ray-traced GI once the camera is still, so the converged image keeps full bounce light. Until the GI plan lands, this rung is what makes the room usable. When walking, it holds 16.7 ms. When still, it climbs back to full quality and keeps accumulating. Every step is deterministic given the reported frame times, so captures stay reproducible.
- **Budgets are target/advisory, never required**, per the project's rules for performance. The scorecard reports measured values rather than blocking unrelated work.
- **This plan comes first.** The other flagship performance plans report their gains on this scorecard, and their realism guards use the same FLIP measurement.

## Implementation

### 1. Walk-mode bench

**File**: `scripts/browser-bench-runner.js`

Add a `--walk <seconds>` mode that drives the flagship demo's walk keys through the page. It records rAF frame intervals and `performance.mark`s for first picture and ready, and writes p50/p95 frame time, load times and the adapter description.

### 2. Load marks

**File**: `site/demos/flagship-room/demo.js`

Emit `performance.mark("flagship:first-picture")` and `performance.mark("flagship:ready")`.

### 3. Scorecard on the status page

**New file**: `site/status/flagship-scorecard.json`

Written by the bench and rendered on the status page, next to the realism board's FLIP value for the same commit.

### 4. Quality ladder governor

**File**: `crates/simbiguity-render-wasm/src/flagship.rs`

Extend the governor from render scale alone to an ordered quality ladder. Expose the current rung in the readouts and the HUD. Unit-test the ladder transitions with synthetic frame times, so the behaviour is deterministic.

## Reused existing code

- `scripts/browser-bench-runner.js` and `scripts/browser-bench/stats.js`
- `render_flagship_report_frame_ms` and `render_flagship_set_render_scale` in `crates/simbiguity-render-wasm/src/flagship.rs`
- The realism board scripts under `scripts/realism/`
- `site/bench-budget.txt` for ratio budgets

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flagship_walk_frame_ms_p95` | ≤ 16.7 | — | advisory | reference Mac, headed Chrome, 1440×900 |
| `flagship_time_to_first_picture_s` | ≤ 2.5 | — | advisory | cold load |
| `flagship_still_realism_flip` | ≤ 0.05 | — | target | after 2 s still, governor at full quality |
| `quality_ladder_backs_off_in_order` | 0 | 0 | required | synthetic over-budget frames lower render scale first, then GI, then shadows |
| `quality_ladder_is_deterministic` | 0 | 0 | required | same frame-time sequence gives the same rung sequence |
| `quality_ladder_falls_back_to_probe_gi` | 0 | 0 | target | sustained over-budget frames with every cheaper rung exhausted select probe GI; still frames restore ray-traced GI |

## Scenarios to Demonstrate

- Scorecard run on the current main: baseline numbers for all three axes.
- Walking fast: the governor drops a rung and the frame time holds.
- Walking at today's GI cost: the governor reaches the probe-GI rung, walking holds near 60 fps, and stopping brings ray-traced GI back.
- Stopping: quality climbs back and the image converges to full realism.
- A deliberately slowed build (`--slow-demo`): the scorecard flags the usability regression.