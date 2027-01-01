---
title: "perf -- The walk-through-a-house demo opens in under 2.0 s instead of 3.8 s by settling its bounce light after the first picture"
mode: backend
createdAt: "2026-12-31T20:59:25Z"
prefix: "perf"
source: manual
---

## Summary

The "Walk Through a House" demo (`site/demos/house/`) takes **3.8 s** from navigation to its ready signal on the reference Mac (`site/status/history/v0.6.0.jsonl`: `"d":"house","l":3800`, unchanged since v0.5.0; `site/status/demo-health.json`: `"loadMs": 3800`). That makes it the second-slowest page in the gallery. The flagship room uses the same renderer, GI and furnished-room kit and is ready in 2.1 s (`"d":"flagship-room","l":2100`). One difference is visible in the code. The house demo's `main` (`site/demos/house/demo.js`) awaits `settleDemoRtGi(exec, draw, { alreadyRendered: true })` **before** setting `document.body.dataset.ready`. That runs up to 16 more full ray-traced GI frames on hardware (`hardwareFrames` in `site/js/wgpu-gi-demo.js`), back to back, on the load path. The flagship room uses `settleDemoRtGiProgressive` (`site/demos/flagship-room/room-lifecycle.js`), which converges GI at most one frame per animation frame after the first picture is up. This plan measures the house's boot phases, moves GI convergence off the load path the way the flagship room does, cuts whatever dominates after that, and brings the load under 2.0 s.

## Key Decisions

- **Measure first.** Add `performance.mark` around `loadHouse` + `pickExecutor` + `fetchScannedModels` (already in parallel via `Promise.all`), `resolveDeviceTier`, `buildHouseView` (`site/demos/house/session.js`: `new House(seed)`, `loadScannedModel`, mesh and texture upload), the first `draw`, and the GI settle. The settle is the leading suspect: 15 extra frames at the measured ~17 ms p50 is about 0.25 s at best, and far more if each settle frame runs the full ReSTIR + SVGF pass. Step 1 decides.
- **Ready keeps the same meaning as the flagship room.** It means the first full picture is on screen, the controls respond, and GI may still be converging. That is the convention `room-lifecycle.js` already uses, and the status page compares the two pages under it. The first frame stays identical. `house_first_frame_unchanged_from_golden` is recorded before any change.
- **The converged picture must not change either.** After the progressive settle finishes, the frame must match the frame the blocking settle produces today, within the realism hash `scripts/browser-bench/demo-health.js` records and the existing frame-replay parity check. A walk that starts during convergence cancels and restarts the settle, as in the flagship room. It must not stack two loops.
- **Second cut, only if step 1 names it.** If `new House(seed)` (`crates/simbiguity-house-wasm/src/house.rs`, `HouseView::new`) or texture upload dominates instead, defer the rooms not visible from the spawn pose. Portal culling (`render-a-whole-house…` completed plan) already knows which rooms those are, so their meshes can upload after ready. This adds no blank or partial first frame.
- **Load time is a speed goal.** Its rows are `target` / `advisory`. The picture rows are `required`.

## Implementation

### 1. Phase marks and goldens

**File**: `site/demos/house/demo.js`
**File**: `site/demos/house/session.js`
**File**: `crates/simbiguity-house-wasm/src/house.rs`

Add the phase marks above, readable by the bench probe. Add `house_first_frame_unchanged_from_golden`, a hash of the first encoded frame for seed 0, and an ignored native test `house_view_build_and_first_encode_cost` against `reference_work_loop`.

### 2. Progressive GI settle

**File**: `site/demos/house/demo.js` (and `site/demos/house/controls.js` if the walk handler must cancel it)

Replace the awaited `settleDemoRtGi` with `settleDemoRtGiProgressive`, set ready after the first draw, and cancel the handle on motion and on `rebuildForSeed`. Unit-test the ordering in `site/demos/house/session.test.js`: ready is set before the settle resolves, and motion cancels it.

### 3. Deferred room uploads (only if step 1 names them)

**File**: `site/demos/house/session.js` (`buildHouseView`)
**File**: `crates/simbiguity-house-wasm/src/house.rs`

### 4. Record

**File**: `site/status/demo-health.json`

Re-record `house`. If the demo-health tooling has a per-demo load ceiling, set the house's to the new value plus the usual headroom.

## Reused existing code

- `settleDemoRtGiProgressive`, `settleDemoRtGi` (`site/js/wgpu-gi-demo.js`)
- The progressive-settle wiring in `site/demos/flagship-room/room-lifecycle.js`
- `buildHouseView` (`site/demos/house/session.js`), `HouseView::new` (`crates/simbiguity-house-wasm/src/house.rs`)
- `measure_interleaved_ratio`, `reference_work_loop` (`crates/simbiguity-core/src/timing.rs`)
- The ready-time probe in `scripts/browser-bench/demo-health.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `house_first_frame_unchanged_from_golden` | 0 | 0 differing words | required | first encoded frame, seed 0, vs pre-change golden |
| `house_view_build_and_first_encode_cost` | ≤ 50% of today | — | advisory | native ms, baseline recorded in step 1 |
| `house_demo_load_seconds` | ≤ 2.0 | — | target | s from navigation to ready, reference Mac; today 3.8 (`v0.6.0.jsonl`) |
| `house_interaction_p95_ms` | ≤ 26.2 | — | advisory | walk p95 must not regress from today's 26.2 ms |

## Scenarios to Demonstrate

- Opening the house demo cold: the first lit hallway appears and responds to the keys while the bounce light finishes settling
- Walking off immediately after load, which cancels and restarts the settle with no stutter
- Changing the house seed, which rebuilds and settles the same way