---
title: "perf -- The light-in-the-air demo opens in under 1.5 s instead of 4 s, with the same first picture"
mode: backend
createdAt: "2026-12-30T02:33:46Z"
prefix: "perf"
source: manual
---

## Summary

The "Light in the air" demo (sunbeams through dust, a smoky study and a foggy hallway) is the slowest page in the gallery to open. The v0.6.0 status history on the reference Mac records 4.0 s from navigation to its ready signal (`site/status/history/v0.6.0.jsonl`, `"d":"air","l":4000`; `site/status/demo-health.json` lists it as `slowestLoadSlug`). Other demos that load the same `simbiguity_render_wasm.wasm` bridge and the same renderer picker are ready in 0.7–1.4 s (`shadows` 685 ms, `obscura` 685 ms, `materials` 1265 ms). So about 3 s of the air demo's load is specific to it. This plan measures where those seconds go, removes the dominant one, and gates the result. The picture stays identical.

## Key Decisions

- **The download is not the suspect.** The wasm bytes and the boot path are shared with `shadows`/`obscura`, so the extra time comes from something only `air` does. In order of likelihood from reading `site/demos/air/demo.js` and `crates/simbiguity-render-wasm/src/air.rs`: (a) compiling the ray-marched participating-media and shadow-map pipelines, which happens inside `pickExecutor` or on the first `frame()`, (b) `air_scene(room, air)` building the room and seeding the motes in WASM, and (c) `AirView::new` priming the shadow cache via `FrameBuf::with_shadow_cache`. The first step is to time each phase. None is assumed.
- **Measure in the page, the same way the status page measures.** Add `performance.mark` around the boot phases (bridge load, `pickExecutor`, `new Air`, mesh upload, first frame) and a native ratio test of `AirView::new` + first `encode`. The browser number is the ready time `scripts/browser-bench/demo-health.js` already records.
- **Keep the first picture exact.** Whatever is deferred (for example compiling the media pipeline in parallel with scene build, or building the two rooms not shown lazily), the first frame shown must match today's, which the existing realism hash and the frame-replay parity check confirm. Pre-compiling in parallel is the preferred shape, following the completed "parallel startup" work. A blank or partial first frame is not acceptable.
- **Load time is a speed goal.** Its rows are `target` or `advisory`, never `required`.

## Implementation

### 1. Phase timings

**File**: `site/demos/air/demo.js`

Add `performance.mark` / `measure` for each boot phase, readable by the bench probe. Add `air_first_frame_hash_unchanged_from_golden` in `crates/simbiguity-render-wasm/src/air.rs`, hashing the first encoded frame of each room, and an ignored native test `air_view_build_and_first_encode_cost` in `crates/simbiguity-render-wasm/src/air.rs` that times `AirView::new` and the first `encode` for each room against `reference_work_loop`.

### 2. Cut the dominant phase

**File**: whichever the timings name. Candidates are `site/js/renderer-select.js` (pipeline creation order), `crates/simbiguity-render-wasm/src/air_scene.rs` (scene and mote seeding) and `crates/simbiguity-render-wasm/src/air.rs` (shadow-cache priming).

### 3. Gate the load time

**File**: `site/status/demo-health.json` (re-recorded by the demo-health run) and the load gate the status page already uses

Record the new `air` load. If the demo-health tooling has a per-demo load ceiling, set `air`'s to the measured value plus the usual headroom.

## Reused existing code

- `AirView::new`, `air_scene` in `crates/simbiguity-render-wasm/src/air.rs` and `crates/simbiguity-render-wasm/src/air_scene.rs`
- `pickExecutor` in `site/js/renderer-select.js`, `loadRender` in `site/js/engines/render.js`
- `measure_interleaved_ratio`, `reference_work_loop` in `crates/simbiguity-core/src/timing.rs`
- The ready-time measurement in `scripts/browser-bench/demo-health.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `air_view_build_and_first_encode_cost` | ≤ 50 | — | target | ms for AirView::new plus the first encode, sunbeam room, reference machine |
| `air_first_frame_hash_unchanged_from_golden` | 0 | — | required | XOR of golden and new encoded first-frame hash, all three rooms |
| `air_view_build_and_first_encode_cost` | ≤ 1.5 | — | advisory | s from navigation to ready on the reference Mac (today 4.0) |

## Scenarios to Demonstrate

- Opening the air demo cold, with phase marks visible in the performance panel
- Switching rooms after load, which does not block either
- The no-float-targets fallback (`#noFloat`), whose load is no slower than before