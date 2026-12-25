---
title: "perf -- Every demo healthy on a real GPU: ready signal everywhere, blank and broken-readout checks, and frame cost during each demo's main interaction"
mode: ui
createdAt: "2026-12-21T21:03:24Z"
prefix: "perf"
order: 6
source: manual
dependsOn: ["perf--scorecard-judges-the-picture-black-frozen-blurry-and-speckled-frames-caught-by-the-real-gpu-walk-runner"]
---

## Summary

A real-GPU survey of all 78 demos on 2026-12-21 (Chrome, WebGPU on Apple Metal, 1440×900 at DPR 2) found pages that were blank, broken or never finished loading, and no automated check catches any of it. Twenty-two demos never set `document.body.dataset.ready`, so no test can tell when they have loaded:

acoustics, aurora, avalanche, bioelectric, ciphers, circuit-lab, circuit-puzzles, epidemics, evolution, films, hello-circuit, hemodynamics, hurricanes, learn, neurons, perception, rc-charging, rhythms, sandbox, signals, turbid, waves.

The existing browser bench times WASM steps under SwiftShader, and the flagship walk runner covers one demo. This plan adds a per-demo health sweep on the real GPU. For every demo in `site/demos/manifest.json` it checks four things:

- that the demo loads and signals ready;
- that the picture is not blank or black;
- that no readout prints `[object Object]`, `NaN` or `undefined`;
- what a frame costs during the demo's main interaction (orbit drag, walk, slider sweep), not only at idle.

## Key Decisions

- **Every demo signals ready.** Use one shared helper that sets `dataset.ready` after the first real frame. Retrofit it into the 22 demos above, and add a repo rule that a new demo cannot ship without it.
- **Each demo declares its main interaction.** Each `demo.toml` gains an `[interaction]` entry, either `orbit`, `walk`, `slider:<id>` or `click:<selector>`. The sweep drives that interaction for 3 s and records rAF intervals plus the demo's own frame/step readouts.
- **Picture checks run on pixels.** Reuse the picture metrics from the flagship plan (black, frozen and speckle detection, `scripts/browser-bench/picture-metrics.js`), plus a blank check: the canvas variance is near zero.
- **The sweep refuses SwiftShader.** It records the adapter and runs only on a real GPU. Its results are published on the status page per demo, as target or advisory levels.
- **Results to date:**
  - indirect: 20 fps (p95 50 ms).
  - circuit-3d-parallel: 30 fps.
  - lightning: a 771 ms solve readout.
  - fluids: 20 ms per step.
  - Slowest loads: air 4.0 s, house 3.8 s and clouds 3.1 s.

## Implementation

### 1. Ready helper and retrofit

**File**: `site/js/frame-pacer.js`

Expose a `markReadyAfterFirstFrame()` helper (or put it in a small new module) and call it from each listed demo's entry script.

### 2. Interaction declarations

**File**: `site/demos/manifest.json`

Carry each demo's `[interaction]` from its `demo.toml` through the manifest build.

### 3. Sweep runner

**New file**: `scripts/browser-bench/demo-health.js`

Runs on Playwright with `channel: "chrome"`, the same launch as `scripts/browser-bench/walk-runner.js`. It writes `site/status/demo-health.json`.

### 4. Repo rule

**File**: `repo-rules/src/build_site_tests.rs`

Every demo's entry script must reach the ready helper.

## Reused existing code

- `scripts/browser-bench/walk-runner.js` and `scripts/browser-bench/stats.js`
- `site/demos/manifest.json`
- `site/status/scorecard-section.js` for rendering

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_demo_marks_ready` | 0 | 0 | required | demos whose entry never reaches the ready helper |
| `demo_health_detects_blank_canvas` | 1 | 0 | required | synthetic flat canvas flagged |
| `demo_health_detects_object_object_readout` | 1 | 0 | required | synthetic readout flagged |
| `demos_without_ready_signal` | 0 | 0 | target | real sweep; 22 on 2026-12-21 |
| `demo_interaction_frame_ms_p95_max` | ≤ 33 | — | advisory | worst demo's p95 during its main interaction |

## Scenarios to Demonstrate

- The status page lists every demo with load time, interaction p95 and picture health.
- A deliberately broken readout shows up red on the page.