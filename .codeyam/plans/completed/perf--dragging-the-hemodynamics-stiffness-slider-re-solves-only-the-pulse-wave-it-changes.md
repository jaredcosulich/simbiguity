---
title: "perf -- Dragging the hemodynamics stiffness slider re-solves only the pulse wave it changes"
mode: backend
createdAt: "2026-12-30T11:07:57Z"
prefix: "perf"
source: manual
---

## Summary

Dragging the artery-stiffness slider in the hemodynamics demo should re-solve only the pulse wave that the slider changes. Today every slider event re-runs everything in `renderAll`: the HRF convolution, the optional ridge deconvolution, the 34 s Balloon–Windkessel simulation, the stiff pulse wave, and the compliant reference pulse, which does not depend on stiffness at all. It then redraws all three charts. The browser bench times the `*_simulate` exports, so each compliance event pays for one balloon run and two Windkessel runs where one Windkessel run is enough. The demo's ceiling is `max_ratio hemodynamics 9.5` / `hemodynamics_simd 8.0` in `site/bench-budget.txt`, the highest of the chart-only demos. This plan memoises each result by its own inputs and leaves every chart pixel the same.

## Investigation

- `site/demos/hemodynamics/demo.js` `renderAll` calls `engine.convolveBlock` / `engine.convolveEvents`, `engine.deconvolve` (when shown), `engine.simulateBalloon(buildNeuralDrive(...))`, and `engine.simulateWindkessel` twice (the second with `COMPLIANT_COMPLIANCE`, `impedance: 0.05` and only `state.resistance` varying). It also replaces the URL hash and redraws all three canvases. The `compliance-slider` and `resistance-slider` `input` listeners call `renderAll` on every event.
- `site/demos/hemodynamics/demo.toml` declares `kind = "slider:compliance-slider"` as the demo's interaction. The bench drives that slider.
- `scripts/browser-bench/probe.js` `classifyWasmExport` counts names ending in `_simulate` as step time, so `hemodynamics_balloon_simulate` and `hemodynamics_windkessel_simulate` (`crates/simbiguity-hemodynamics-wasm/src/lib.rs`) are what the ratio measures.
- `site/js/engines/hemodynamics.js` wraps those exports. `site/js/engines/hemodynamics.test.js` covers the wrappers.

## Key Decisions

- **Memoise by input, in the page.** Keep the last inputs and result for each of the HRF series, deconvolution, balloon run, stiff pulse and compliant pulse. A result is recomputed only when its own inputs change. A compliance drag then recomputes one Windkessel run, and a resistance drag two. No engine code changes, and the WASM numbers are identical by construction.
- **Redraw only the charts whose data changed.** The timeline and balloon canvases are skipped on a compliance-only change, and so is the URL-hash write when the hash is unchanged (already guarded). A resize still redraws all three.
- **The cache lives in a small module with its own tests**, `site/demos/hemodynamics/memo.js` (new), so `demo.js` stays thin.
- **Ceilings only go down.**

## Implementation

### 1. Memo module and tests

**New file**: `site/demos/hemodynamics/memo.js`

Add a keyed last-value cache (`memoLast(keyFn, computeFn)`). Add `site/demos/hemodynamics/memo.test.js` (new) with `it()` blocks, each under a `//` description comment. Title them `compliance_change_reruns_one_windkessel_only` (a compliance change re-runs one Windkessel and no balloon simulation) and `resistance_change_reruns_both_pulses_only` (a resistance change re-runs both pulses and nothing else), using a counting stub engine.

### 2. Use it in renderAll

**File**: `site/demos/hemodynamics/demo.js`

Route each engine call in `renderAll` through the memo, keyed on exactly the state fields it reads. Track which series changed and redraw only those charts.

### 3. Re-measure and lower the ceilings

**File**: `site/bench-budget.txt`

Run the browser bench for `hemodynamics` (scalar and SIMD), then lower both ceilings to the measured value plus the file's usual headroom.

## Reused existing code

- `TIMELINE_DT_S`, `TIMELINE_DURATION_S`, `PULSE_DT_S`, `PULSE_DURATION_S`, `COMPLIANT_COMPLIANCE`, `formatHash` in `site/demos/hemodynamics/state.js`
- `drawTimelineChart` in `site/demos/hemodynamics/timeline-chart.js`, `drawBalloonChart` / `drawPulseChart` in `site/demos/hemodynamics/charts.js`
- Engine wrappers in `site/js/engines/hemodynamics.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `compliance_change_reruns_one_windkessel_only` | 1 | 0 | target | `*_simulate` calls per compliance event (today 3) |
| `resistance_change_reruns_both_pulses_only` | 2 | 0 | target | `*_simulate` calls per resistance event |
| `hemodynamics_browser_ratio` | ≤ 3.5 | — | advisory | browser ratio under the compliance drag, ceiling 9.5 today |

## Scenarios to Demonstrate

- Dragging the stiffness slider: the pulse chart updates and the timeline stays put
- Clicking the timeline to add an event still re-runs the HRF and balloon