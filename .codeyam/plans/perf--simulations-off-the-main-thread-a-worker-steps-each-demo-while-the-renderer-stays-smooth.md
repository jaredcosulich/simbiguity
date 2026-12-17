---
title: "perf -- Simulations off the main thread: a worker steps each demo while the renderer stays smooth"
mode: ui
createdAt: "2026-12-17T14:08:26Z"
prefix: "perf"
source: manual
dependsOn: ["perf--measure-every-demo-s-speed-in-the-browser-per-demo-step-encode-and-frame-time-gated-by-ratio-budgets"]
---

## Summary

Run simulations off the main thread. Every demo runs its simulation step and its scene encoding in the same requestAnimationFrame callback as input handling, so a heavy step stalls the frame and the camera stutters. There are no Web Workers, `SharedArrayBuffer` or wasm threads anywhere in `site/js`. The earlier SIMD plan noted that wasm threads need cross-origin isolation headers, which GitHub Pages cannot send. This plan moves stepping into a worker using transferable buffers, which needs no special headers, and prepares an optional route to multi-threading.

## Key Decisions

- One simulation worker per demo, loading the same bridge `.wasm`. The main thread sends inputs; the worker steps and returns the state the renderer needs in transferable ArrayBuffers (ping-pong, no copies).
- The renderer interpolates between the last two simulation states, which the smoothness work already supports, so rendering runs at display rate while the simulation runs at its own fixed step.
- A generic worker host and message protocol shared by all demos, so each demo opts in with a few lines.
- Later option, not required here: a service-worker shim that adds cross-origin isolation headers on GitHub Pages, enabling `SharedArrayBuffer` and wasm threads for parallel stepping.

## Implementation

### 1. Worker host

**New file**: `site/js/engines/sim-worker.js`

Loads a bridge, runs the fixed-step loop, posts state buffers.

### 2. Main-thread client

**File**: `site/js/engines/bridge.js`

Optional worker mode with the same API demos use today.

### 3. Adopt in the heaviest demos

Start with the 16.7 ms frame-paced demos (forest, quakes town, fireflies, gaits) and the sea.

## Reused existing code

- `site/js/engines/bridge.js` (bridge loading, SIMD choice)
- `site/js/frame-pacer.js` (frame timing)
- the interpolated fixed-step smoothness work in the render pipeline

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `worker_and_main_thread_states_match` | 0 | — | required | bit differences after N steps, same inputs |
| `forest_main_thread_frame_p99` | ≤ 16.7 ms | — | target | browser bench, while the simulation steps a year |

## Scenarios to Demonstrate

- Forest demo stepping centuries while the camera stays smooth
- Same seed in worker mode and main-thread mode giving identical results