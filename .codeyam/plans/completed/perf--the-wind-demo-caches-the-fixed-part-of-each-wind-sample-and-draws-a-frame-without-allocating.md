---
title: "perf -- The wind demo caches the fixed part of each wind sample and draws a frame without allocating"
mode: backend
createdAt: "2026-12-30T11:07:40Z"
prefix: "perf"
source: manual
---

## Summary

The wind demo should not re-derive things every frame that change only when the user moves a slider. Each frame it recolours a 48 × 48 gust texture by sampling the full wind (steady base field + turbulence) and the gust envelope at every texel. It drives 400 grass tiles through a closure that looks up the terrain height twice per tile. It re-traces 20 streamline ribbons into new meshes and freshly allocated buffers. In every case the terrain height, roughness, friction velocity and steady base wind are fixed until `set_wind` or the roughness slider changes them; only the turbulence part moves. The demo's p95 frame is 24.4 ms in `site/status/history/v0.6.0.jsonl` (`max_ratio wind 7.5`). This plan caches the fixed per-sample terms, reuses buffers, and leaves the picture bit-identical.

## Investigation

- `crates/simbiguity-wind-wasm/src/scene.rs` `advance` runs `wind_field.step` and `grass_field.step_with` at `SUBSTEP_S = 1/30`. Its closure calls `terrain_height_at` and then `wind_at`, and `WindField::wind_at` (`crates/simbiguity-wind/src/field.rs`) looks up `terrain_height_at`, `roughness_at` and `friction_velocity_at` again before the turbulence call. `sync_visuals` then runs `bake_terrain_texture`, `pack_bend_rgba8` plus a `clone_from` into the scene's grass texels, and `build_streamline_meshes`.
- `crates/simbiguity-wind-wasm/src/geometry.rs` `bake_terrain_texture` allocates `vec![0u8; n*n*4]` each frame and, per texel, calls `terrain_height_at`, `wind_at` and `gust_envelope_at`. `build_streamline_meshes` builds two new `Mesh` values with per-line `Vec::with_capacity` buffers.
- `crates/simbiguity-wind/tests/alloc_free.rs` `warm_step_allocates_nothing` covers the engine step only, not the bridge's frame.

## Key Decisions

- **Measure first.** Add a native breakdown of the wind step, grass step, texture bake, bend packing and streamline build on the ridge preset, then attack the largest.
- **Cache what is fixed.** Per texel and per grass tile, store the terrain height, roughness, friction velocity and steady base wind. Refresh them in `set_wind` and the roughness setter, which are the only paths that re-solve the field. Per frame, add only the turbulence and gust terms. This needs a `WindField` method that takes the cached terms, for example `wind_at_cached(pos, cached)`, which does the same arithmetic in the same order as `wind_at`. That keeps it bit-identical.
- **Bit-identical picture.** Encoded frame words, texture bytes and mesh bytes for a scripted run equal today's. `determinism_golden_matches` in `crates/simbiguity-wind-wasm/src/determinism.rs` and `ridge_fingerprint_is_bit_deterministic` stay green unchanged.
- **Ceilings only go down.**

## Implementation

### 1. Cost test, breakdown and allocation guard

**File**: `crates/simbiguity-wind-wasm/src/tests.rs`

Add `wind_warm_frame_allocates_nothing` (counting allocator, as in `warm_step_allocates_nothing`) and an ignored `same_run_ratio` test, `wind_frame_cost_ratio`, using `measure_interleaved_ratio` / `check_ratio_budget` against today's frame path. Print the per-stage breakdown.

### 2. Cached fixed terms in the wind engine

**File**: `crates/simbiguity-wind/src/field.rs`

Add the cached-terms sampling method beside `wind_at` and a unit test, `cached_wind_sample_is_bit_identical_to_wind_at`, asserting it is bit-identical to `wind_at` at many points across all four presets.

### 3. Use the cache in the bridge and reuse buffers

**Files**: `crates/simbiguity-wind-wasm/src/scene.rs`, `crates/simbiguity-wind-wasm/src/geometry.rs`

Build the per-texel and per-tile caches at construction and in the setters. Bake the texture in place, pack the grass bend directly into the scene's texels with no clone, and have the streamline builder write into the existing meshes' vectors.

### 4. Re-measure and lower the ceiling

**File**: `site/bench-budget.txt`

Lower `wind` to the measured ratio plus headroom.

## Reused existing code

- `WindField::wind_at`, `WindField::gust_envelope_at`, `WindField::terrain_height_at` in `crates/simbiguity-wind/src/field.rs`
- `GrassField::step_with`, `GrassField::pack_bend_rgba8` in `crates/simbiguity-plants/src/grass.rs`
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `determinism_golden_matches` | 0 | 0 | required | wind golden unchanged |
| `cached_wind_sample_is_bit_identical_to_wind_at` | 0 | 0 | required | differing bits across presets |
| `wind_warm_frame_allocates_nothing` | 0 | 0 | target | heap allocations in a warm frame |
| `wind_frame_cost_ratio` | ≤ 0.5 | — | target | new frame ÷ today's frame, ridge preset |
| `wind_browser_p95_frame` | ≤ 16.7 ms | — | advisory | browser p95, 24.4 ms in v0.6.0 |

## Scenarios to Demonstrate

- A stage-by-stage cost table for one wind frame, before and after
- Moving the wind slider still recolouring the gusts and re-bending the grass