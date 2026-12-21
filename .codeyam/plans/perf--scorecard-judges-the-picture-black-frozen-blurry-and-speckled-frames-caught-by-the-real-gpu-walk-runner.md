---
title: "perf -- Scorecard judges the picture: black, frozen, blurry and speckled frames caught by the real-GPU walk runner"
mode: ui
createdAt: "2026-12-21T20:06:42Z"
prefix: "perf"
order: 4
source: manual
---

## Summary

The flagship scorecard measured frame times and passed while the room went black and blurred. Its walk runner (`scripts/browser-bench/walk-runner.js`) records rAF intervals and load marks but never looks at the picture. rAF kept firing at 16.7 ms while the canvas was black, so the numbers looked perfect. This plan teaches the walk runner to judge what the user sees, so a regression like the one on 2026-12-21 fails the scorecard instead of reaching the user.

## Key Decisions

- **Read the canvas, not the page.** Capture canvas frames at fixed points in a scripted sequence: load, still, walk, look and stop. Screenshots must come from the real GPU, so refuse to run under SwiftShader.
- **Five cheap picture metrics, all computed in plain JS on the captured pixels:**
  - black frames: mean luminance under 5 %;
  - frozen frames: identical frames while input says the camera moved;
  - sharpness ratio: Laplacian variance walking ÷ still;
  - speckle fraction: pixels over 4× their local median;
  - WebGPU `uncapturederror` count.
- **Report them on the scorecard as a fourth "picture" axis**, beside load, usability and realism. The levels are target and advisory, per the project rules.
- **Script the sequence that broke:** walk, stop, then look. Also run a walk/stop toggle loop.

## Implementation

### 1. Picture capture and metrics

**File**: `scripts/browser-bench/walk-runner.js`

Add the capture schedule and metric functions, in a new helper module next to it.

**New file**: `scripts/browser-bench/picture-metrics.js`

Luminance, Laplacian variance, speckle and frozen-frame detection over RGBA arrays, unit-tested with synthetic images.

### 2. Scorecard axis

**File**: `site/status/flagship-scorecard.json`

Add the picture metrics. `site/status/scorecard-section.js` renders the new axis card.

## Reused existing code

- `scripts/browser-bench/walk-runner.js`, `scripts/browser-bench/walk.js` and `scripts/browser-bench/stats.js`
- `site/status/scorecard-axis-card.js` and `site/status/scorecard-data.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `picture_metrics_detects_black_frame` | 1 | 0 | required | synthetic all-black frame flagged |
| `picture_metrics_detects_frozen_frames` | 1 | 0 | required | identical frames during movement flagged |
| `picture_metrics_sharpness_ratio_of_blurred_image` | ≤ 0.5 | — | required | a 4 px box-blur of a test chart halves Laplacian variance or more |
| `flagship_walk_black_frames` | 0 | 0 | target | real-GPU scripted walk/stop/look |

## Scenarios to Demonstrate

- The scorecard on v0.5.0 flags black frames and a low sharpness ratio.
- After the black-screen fix and the governor plan land, the picture axis turns green.