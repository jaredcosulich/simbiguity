---
title: "perf -- The moist-air clouds demo opens in under 1.5 s instead of 3.1 s, with the same first picture"
mode: backend
createdAt: "2026-12-31T20:59:13Z"
prefix: "perf"
source: manual
---

## Summary

The "Moist Air: Dew, Fog, Rising Parcels & Cumulus Clouds" demo (`site/demos/clouds/`) takes **3.1 s** from navigation to its ready signal on the reference Mac (`site/status/history/v0.6.0.jsonl`: `"d":"clouds","l":3100`, unchanged since v0.5.0; `site/status/demo-health.json`: `"loadMs": 3100`). It is the third-slowest page in the gallery, behind `air` (4.0 s, which has its own completed plan) and `house` (3.8 s). Its 2D charts are cheap. The cost sits in `init3dViewport` (`site/demos/clouds/demo.js`), which runs before `document.body.dataset.ready` is set. That function calls `pickExecutor`, then `engine.createCloudScene()`, which runs `CloudSceneView::new` (`crates/simbiguity-weather-wasm/src/cloud_scene.rs`). That in turn bakes the valley texture and mesh and generates a **128³ Perlin–Worley volume** (`CloudNoiseVolume::generate(CLOUD_NOISE_SEED, CLOUD_VOLUME_SIZE)`, 2.1 M voxels, `generate_base_shape_volume` in `crates/simbiguity-render/src/cloud_noise.rs`). Then `uploadCloudSceneAssets` uploads all of it. This plan measures those phases, removes the dominant one, and brings the load under 1.5 s with an identical first picture.

## Key Decisions

- **Measure first; the volume is the suspect, not the verdict.** The `lightning` demo also builds a 128³ volume (`crates/simbiguity-lightning-wasm/src/scene.rs`) and records 620 ms. The `weather` demo builds one in `crates/simbiguity-render-wasm/src/weather_view.rs` and records 1 555 ms. So either those pages generate it after their ready signal or the clouds page pays for something else. Step 1 times each phase in the page and natively, and the plan's order of work follows those numbers.
- **Candidate cuts, each kept only if it moves its measured phase:**
  - Generate the volume once at 128³ in a bit-identical faster kernel: per-z-slice Perlin lattice reuse, Worley cell search limited to the 27 neighbouring cells with an early-out on distance, and `f32` lanes via `simbiguity_math` SIMD where the `.simd.wasm` build allows. The bytes must match today's exactly. `cloud_volume_128_bytes_unchanged_from_golden` pins a hash of the current output first.
  - Ship the volume as a precomputed asset only if generation cannot be made cheap. This is a fallback, because it adds 2 MB to the download.
  - Build the 3D scene in parallel with the 2D charts' first render. The ready signal still waits for the first 3D frame, so the measured "ready" stays honest.
- **Shared code, shared win.** `generate_base_shape_volume` is also used by the weather and lightning demos, so a faster kernel helps them too. Their load numbers are re-recorded, and neither may get slower.
- **Load time is a speed goal.** Its rows are `target` or `advisory`. The golden-hash rows are `required`, because a changed cloud field is a different picture.

## Implementation

### 1. Phase timings and goldens

**Files**: `site/demos/clouds/demo.js`, `crates/simbiguity-weather-wasm/src/cloud_scene.rs`, `crates/simbiguity-render/src/cloud_volumes.rs`

Add `performance.mark` / `measure` around `loadWeather`, `pickExecutor`, `createCloudScene`, `uploadCloudSceneAssets` and the first `draw`. Add an ignored native ratio test, `cloud_scene_view_new_cost`, against `reference_work_loop`. Add the two golden tests from Acceptance Values. Record the measured split in the plan journal.

### 2. Cut the dominant phase

**File**: whichever step 1 names. Likely `crates/simbiguity-render/src/cloud_noise.rs` (`accumulate_perlin_grid`, `accumulate_worley_grid`, `generate_base_shape_volume`), otherwise `crates/simbiguity-weather-wasm/src/cloud_scene.rs` (`build_valley_texture`, `build_sky_ibl`) or `site/demos/clouds/scene-3d.js`.

### 3. Record and gate

**Files**: `site/status/demo-health.json`, `crates/simbiguity-core/src/timing.rs` (survey row for `cloud_volume_128_generation_time`)

Re-record `clouds`, `weather` and `lightning` load times. Add `cloud_volume_128_generation_time` (`#[ignore = "same_run_ratio"]`) with a ceiling at the new measured ratio plus the usual 1.5× headroom.

## Reused existing code

- `CloudNoiseVolume::generate` (`crates/simbiguity-render/src/cloud_volumes.rs`), `generate_base_shape_volume` (`crates/simbiguity-render/src/cloud_noise.rs`)
- `CloudSceneView::new` (`crates/simbiguity-weather-wasm/src/cloud_scene.rs`)
- `init3dViewport` and `init` in `site/demos/clouds/demo.js`, `uploadCloudSceneAssets` in `site/demos/clouds/scene-3d.js`
- `pickExecutor` (`site/js/renderer-select.js`), `loadWeather` (`site/js/engines/weather.js`)
- `measure_interleaved_ratio`, `reference_work_loop`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)
- The ready-time probe in `scripts/browser-bench/demo-health.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cloud_volume_128_bytes_unchanged_from_golden` | 0 | 0 differing bytes | required | hash of the 128³ volume for `CLOUD_NOISE_SEED` vs the pre-change golden |
| `cloud_scene_first_frame_unchanged_from_golden` | 0 | 0 differing words | required | first encoded command buffer of `CloudSceneView` |
| `cloud_scene_view_new_cost` | ≤ 50% of today | — | target | native ms for `CloudSceneView::new`, baseline recorded in step 1 |
| `clouds_demo_load_seconds` | ≤ 1.5 | — | target | s from navigation to ready, reference Mac; today 3.1 (`v0.6.0.jsonl`) |
| `weather_demo_load_seconds` | ≤ 1.555 | — | advisory | must not regress from today's 1 555 ms |

## Scenarios to Demonstrate

- Opening the clouds demo cold, with the phase marks in the performance panel and the same afternoon cumulus first picture
- Switching to the night-fog panel right after load, which shows the valley fog with no further stall
- The software-renderer fallback (`isSoftwareExecutor`), whose load is no slower than before