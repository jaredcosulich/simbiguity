---
title: "perf -- Flagship room build off the critical path: skip the CPU probe prebake when ray-traced GI is on, and build the room in a worker"
mode: ui
createdAt: "2026-12-18T23:12:39Z"
prefix: "perf"
source: manual
---

## Summary

Building the Flagship Period Room in WASM blocks the main thread before anything can draw. Measured natively at `opt-level = 3`, `render_flagship_new` takes 543 ms. Of that, 430 ms is the eager live irradiance-probe prebake: `render_flagship_new_baked`, which skips it, takes 114 ms. In the browser the 543 ms is likely 1–2 s. The default URL (no `baked`) always takes the slow path in `createFlagshipHandle` (`site/js/flagship-bridge-io.js`). It does so even on WebGPU, where live ReSTIR GI replaces the CPU probes (`activeProbeEntry` in `wgpu-bindgroups.js`). After that, `syncDemoRtGi(..., "full")` packs the BVH: 82 ms natively and 8.3 MB copied out of WASM and uploaded. This plan removes the work the chosen renderer does not need and moves the rest off the main thread.

## Key Decisions

- **Skip the probe prebake when RT GI will be active.** Construct with `new_baked` semantics on WebGPU+RT GI. Bake probes lazily (on a switch to `?gi=probes` or WebGL2, or in idle time) and keep them identical to the eager bake. Rendering is deterministic, so the probe values must not change.
- **Build the room in a worker.** The room build, probe bake and BVH pack are pure Rust over WASM memory. Running them in a module worker (the procedural texture worker, `texture-worker.js`, is the pattern) keeps the page responsive while they run. Results come back as transferable buffers.
- **Ship a prebuilt BVH (optional).** The packed trace scene is deterministic for a given seed and preset, so it could be precomputed at site-build time like `.sbbake`. Measure the worker path first; ship a prebuilt asset only if the worker is not enough. This is a trade-off between download size and compute.
- **Free the copy-out.** Upload the trace pack straight from a WASM memory view without an intermediate JS copy, where the executor allows it.

## Implementation

### 1. Renderer-aware construction

**File**: `site/js/flagship-bridge-io.js`

`createFlagshipHandle` takes a `probes: "eager" | "lazy"` hint. `demo.js` passes `lazy` when `exec.backend === "webgpu"` and RT GI is enabled.

**File**: `crates/simbiguity-render-wasm/src/flagship.rs`

Add a `render_flagship_bake_probes(handle)` export for the lazy bake, and make it a no-op when the probes already exist.

### 2. Worker build

**New file**: `site/demos/flagship-room/room-worker.js`

Instantiates the render WASM, builds the room and packs the BVH, then transfers the meshes, textures and trace pack back. The main thread constructs the view from them, or keeps the worker as the owner of the simulation state if that turns out simpler. Decide during Explore after reading `flagship-bridge.js`.

### 3. Measure

Add a native timing test (ratio-based per CLAUDE.md's timing rules, listed in `timing-inventory.toml`) that guards the new-without-probes cost relative to the full build.

## Reused existing code

- `render_flagship_new_baked` and `FlagshipView::new_for_bake` in `crates/simbiguity-render-wasm/src/flagship.rs`
- `createFlagshipHandle` in `site/js/flagship-bridge-io.js`
- The module-worker pattern in `site/js/texture-assets.js` (`runWorkerBakeJob`)
- `simbiguity_core::timing::measure_interleaved_ratio` for the regression guard

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flagship_new_lazy_probes_ms_ratio` | ≤ 0.3 | — | target | lazy build cost / eager build cost (native 114/543 ≈ 0.21) |
| `lazy_probe_bake_matches_eager` | 0 | 0 | required | probe values bit-identical to the eager bake |
| `flagship_main_thread_blocked_during_load` | ≤ 200 ms | — | advisory | longest main-thread task during load in the browser |
| `flagship_realism_flip_unchanged` | ≤ 0.01 | — | target | FLIP of the default flagship view against the pre-change capture: speed must not cost realism |

## Scenarios to Demonstrate

- Cold load on WebGPU: the room appears without a long frozen page.
- Switching to `?gi=probes` bakes probes lazily and the image matches today's.
- The WebGL2 fallback still uses probes and is correct.
- The baked deep link (`#baked=1`) is unchanged.