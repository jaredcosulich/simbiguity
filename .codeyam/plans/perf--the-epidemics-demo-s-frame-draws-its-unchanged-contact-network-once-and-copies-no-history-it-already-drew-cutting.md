---
title: "perf -- The epidemics demo's frame draws its unchanged contact network once and copies no history it already drew, cutting its p95 from 17.8 ms to under 16.7 ms with the same outbreak"
mode: backend
createdAt: "2027-01-02T12:19:08Z"
prefix: "perf"
source: manual
---

## Summary

The epidemics demo (`site/demos/epidemics/`) has a p95 frame of **17.8 ms** in both the v0.5.0 and v0.6.0 release runs (`site/status/history/v0.6.0.jsonl`, reference Mac), over the 16.7 ms 60 fps line. Its browser ratio ceiling in `site/bench-budget.txt` is **`max_ratio epidemics 6.0`** (`epidemics_simd 4.5`), double the 3.0 most demos meet, and no perf plan has touched it. Reading the frame loop (`startLoop` in `site/demos/epidemics/demo.js`) shows repeated work on every animation frame for one `step(STEP_DT, 1)`:

- `snapshot()` in `site/js/engines/epidemics.js` **copies** the statuses, comparison statuses, the whole growing history series and the whole Gillespie ensemble into fresh typed arrays (`new Float32Array(view)`).
- `drawVillage` in `site/demos/epidemics/network-view.js` redraws **every edge of the contact network twice** (all edges, then infected edges) and every villager, although the geometry never changes and only a few statuses flip per step.
- `drawCurveChart` redraws the full history and ensemble curves.

Make the frame do only what changed, with the outbreak unchanged bit for bit.

## Key Decisions

- **Measure first, cut the top phase.** Run the browser bench (`cargo xtask browser-bench`, harness in `xtask/src/browser_bench.rs`) with the in-page step / encode / draw split and record the per-phase numbers in the plan's journal before changing code. If the measurement shows a different dominant phase than the three above, cut that one; the acceptance rows stay the same.
- **Static layer + dirty villagers.** Draw the network edges once into an offscreen canvas per geometry and blit it. Repaint only villagers whose status byte changed since the last frame; diff against the previous status array, which is kept, not reallocated. Infected-edge highlighting is redrawn only for edges touching changed nodes.
- **Views, not copies.** `snapshot()` returns typed-array views over WASM memory, refreshed when the memory buffer is detached. History is read incrementally from the last drawn index. The chart appends new segments instead of repainting the whole series.
- **Same simulation.** No change to `crates/simbiguity-epidemics` or the step order. The existing state fingerprint in `crates/simbiguity-epidemics-wasm/src/determinism.rs` must match before and after over 100 simulated days.
- Never raise or relax a budget: lower `max_ratio epidemics` to the new measured value plus the usual headroom once it lands.

## Implementation

### 1. Zero-copy snapshot reads

**File**: `site/js/engines/epidemics.js`

`snapshot()` hands out cached views over WASM memory and an incremental history cursor.

### 2. Cached network layer and dirty repaint

**File**: `site/demos/epidemics/network-view.js`

Offscreen edge layer keyed on geometry. The per-frame path repaints only changed villagers and their infected edges. A full redraw happens on resize, scene change or villager click.

### 3. Incremental curve chart

**File**: `site/demos/epidemics/chart-view.js`

Append new history segments and repaint fully only on rescale.

### 4. Tests and budget

**File**: `site/demos/epidemics/network-view.test.js`

Add tests (`it()` titles `network_layer_cache_matches_full_redraw` and `step_repaints_only_changed_villagers`) that a step flipping k statuses repaints exactly k villagers, and that a cached-layer frame and a full redraw produce identical pixels on a fixed snapshot. Update `site/bench-budget.txt` to the new measured ceilings.

## Reused existing code

- `markReadyAfterFirstFrame` / the FramePacer step-encode split from `site/js/frame-pacer.js`
- State fingerprint in `crates/simbiguity-epidemics-wasm/src/determinism.rs`
- `pickVillager` hit layout in `site/demos/epidemics/network-view.js` (unchanged)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `epidemics_outbreak_fingerprint_unchanged` | 0 | 0 | required | differing fingerprint bits after 100 days vs pre-change golden |
| `network_layer_cache_matches_full_redraw` | 0 | 0 | required | differing pixels on a fixed snapshot |
| `step_repaints_only_changed_villagers` | 0 | 0 | required | extra repaints |
| `"epidemics"` | ≤ 3.0 | — | target | browser ratio (today's ceiling 6.0) |
| `"epidemics_simd"` | ≤ 3.0 | — | target | today's ceiling 4.5 |
| `epidemics_frame_p95` | ≤ 16.7 ms | — | target | reference Mac, today 17.8 ms |
| `epidemics_frame_p95` | ≤ 8 ms | — | advisory | half a 60 fps frame |

## Scenarios to Demonstrate

- Outbreak at R0 = 2.5 playing at 60 fps with identical curves to before
- Scale-free network with hub vaccination (largest edge count)
- Clicking a villager (forces a full redraw) mid-outbreak