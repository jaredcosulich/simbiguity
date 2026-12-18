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
- **Reuse the existing headless-Chromium bench** (`scripts/browser-bench-runner.js`) and add a scripted walk mode. It needs Playwright. The bench currently cannot run on the dev Mac because Playwright is not installed, so the plan documents that setup step (or uses the pinned Chromium that `scripts/browser-bench/chromium-lock.js` expects). The plan must also report the GPU adapter it ran on, because headless Chrome may fall back to SwiftShader, whose numbers are not representative. Real-GPU numbers come from a headed run on the reference Mac.
- **The quality governor spends spare time on realism.** It extends the existing dynamic render-scale governor (`look.governor` in the flagship view, fed by `reportFrameMs`) into a small ladder, in order: render scale → GI scale → GI samples/amortisation → shadow-cascade resolution. When walking, it holds 16.7 ms. When still, it climbs back to full quality and keeps accumulating. Every step is deterministic given the reported frame times, so captures stay reproducible.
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

## Scenarios to Demonstrate

- Scorecard run on the current main: baseline numbers for all three axes.
- Walking fast: the governor drops a rung and the frame time holds.
- Stopping: quality climbs back and the image converges to full realism.
- A deliberately slowed build (`--slow-demo`): the scorecard flags the usability regression.