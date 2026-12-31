---
title: "perf -- The caustics demo frame traces each pool cell once for all three colours, allocates nothing, and drops its browser ratio from 55 to 12"
mode: backend
createdAt: "2026-12-31T07:42:20Z"
source: manual
---

## Summary

The caustics demo (`site/demos/caustics/`, "Dancing Light on a Pool Floor") has one of the loosest browser frame-cost ceilings of any demo. `site/bench-budget.txt` allows `max_ratio caustics 55.0` and `caustics_simd 55.0` (demo cost divided by the same-page WASM reference work loop), against the 3.0 most demos meet. Only the fluids, surf and aurora demos sit higher. The SIMD build gets no tighter ceiling than the scalar one, which suggests the hot loop does not vectorise. Each animated frame does four things on the CPU: `pool.step(1)` (ripple `Tank` step), then `optics_caustics_eval_spectral` (`crates/simbiguity-optics-wasm/src/caustics_abi.rs`), which calls `caustic_irradiance_grid_rgb` on the 128×128 surface, then `CausticsScene::update_from_caustics` (re-bakes floor and wall caustic textures, rebuilds the water mesh), then `encode`. `caustic_irradiance_grid_rgb` (`crates/simbiguity-optics/src/spectral.rs`) allocates a fresh `width·8` scratch vector and a new `SpectralCausticMap` on every call. It also traces the refraction once per colour channel, although only the refractive index differs between channels. The native gate `spectral_caustics_128x128_step` (`crates/simbiguity-optics/tests/caustics_budget.rs`) checks only the median of 7 samples against 3.0 ms, and it covers the caustic map alone, not the demo frame. This plan measures the full frame, removes the per-frame allocations and the repeated geometry, and tightens the ceilings, with the caustic maps and readouts bit-identical.

## Investigation

- Demo loop: `tick` in `site/demos/caustics/demo.js` calls `pool.step(1)`, then `renderOnce(intervalMs)`, which calls `pool.evalSpectral(...)` and then draws. The grid is `NX = NY = 128` (`site/demos/caustics/state.js`).
- `caustic_irradiance_grid_rgb` validates its input, allocates `scratch = vec![0.0; width * 8]`, and calls `caustic_channel_with_scratch` three times (R, G, B). Each call recomputes surface normals, Fresnel transmittance and the refracted-ray footprint for every cell.
- `update_from_caustics` (`crates/simbiguity-optics-wasm/src/caustics_scene.rs`) re-bakes the floor texture (`bake_floor_caustics_texture`, `caustics_lighting.rs`) and the wall texture (`bake_wall_caustics_texture`), and rebuilds the water mesh (`update_water_volume_mesh`, `caustics_geometry.rs`) every call. It skips depth, dispersion and sun changes when they are unchanged, but never skips the caustic bakes themselves. When the pool is still (no ripples, the lens preset), the surface does not change between frames, and nothing has to be redone.
- `demo-health.json` records caustics at p50 16.7 / p95 17.4 / p99 19.2 ms on the reference Mac. The display rate holds, so the cost shows in the ratio budget and on slower machines.

## Key Decisions

- **Re-measure first.** Record browser baselines for `caustics` and `caustics_simd`, plus native per-stage p50/p99 (`tank step`, `caustic map`, `texture bake`, `mesh rebuild`, `encode`), before changing any code. Then fix the stage that dominates.
- **One geometry pass for three channels.** Compute normals and Fresnel geometry once per cell, and refract and splat per channel inside the same loop. Each channel's accumulator must receive the same additions **in the same order** as today, so the maps stay bit-identical. If the splat order cannot be preserved, keep the per-channel passes and share only the precomputed normals.
- **Allocation-free steady state.** Add `caustic_irradiance_grid_rgb_into(&mut SpectralCausticMap, &mut scratch, …)`, keep the buffers in the pool session, and leave the allocating function as a thin wrapper. Add an `alloc_free`-style check like `crates/simbiguity-moisture/tests/alloc_free.rs`.
- **Skip unchanged work.** Hash the height field (or use the tank's step counter plus a lens flag). When neither the surface nor the inputs changed, `optics_caustics_eval_spectral` reuses the last map and skips the texture re-bake and the upload.
- **Gate on p99 with `FramePacingStats`**, the way `river_256x256_step` does. The current gate is a 7-sample median of the map stage alone.
- **Bit-identical invariant:** for a fixed seed, the drop preset over 300 frames gives identical `SpectralCausticMap` channels, identical `OUT_F64` readouts, and identical baked texture bytes, before and after.

## Implementation

### 1. Stage timings and p99 gate

**Files**: `crates/simbiguity-optics/tests/caustics_budget.rs`, `crates/simbiguity-optics-wasm/src/` (new `caustics_frame_budget` test module), `crates/simbiguity-optics/timing-inventory.toml`

Rewrite `spectral_caustics_128x128_step` to record 120 samples with `FramePacingStats::record` and `FramePacingStats::check_budget`. Add `caustics_demo_frame_stage_timings` for the bridge frame (tank step, map, bakes, mesh, encode at 2560×1440). Register both in the timing inventory. The wasm crate gets its own inventory if it has none, following `crates/simbiguity-locomotion-wasm/timing-inventory.toml`.

### 2. Single-pass, allocation-free RGB map

**File**: `crates/simbiguity-optics/src/spectral.rs` (with the shared kernel in `crates/simbiguity-optics/src/caustics.rs`)

`caustic_irradiance_grid_rgb_into` plus a fused per-cell loop, under the ordering constraint above.

### 3. Skip unchanged frames in the bridge

**Files**: `crates/simbiguity-optics-wasm/src/caustics_abi.rs`, `caustics_scene.rs`, `caustics_lighting.rs`

Keep the map and scratch buffers in `PoolSession`, add the change detection, and re-bake textures only when the map changed.

### 4. Tighten the ceilings

**File**: `site/bench-budget.txt`

Lower `caustics` and `caustics_simd` to the re-measured value plus the file's usual headroom.

## Reused existing code

- `caustic_irradiance_grid_rgb`, `SpectralCausticMap`, `caustic_channel_with_scratch` from `crates/simbiguity-optics/src/spectral.rs` / `caustics.rs`
- `PoolSession`, `with_pool` from `crates/simbiguity-optics-wasm/src/lib.rs`; `CausticsScene::update_from_caustics` from `caustics_scene.rs`
- `FramePacingStats::record` / `FramePacingStats::check_budget` from `simbiguity-core` timing, as used by `river_256x256_step` in `crates/simbiguity-rivers/tests/realtime_budget.rs`
- `spectral_caustics_conserves_power_per_channel` (existing energy-conservation check), which must keep passing unchanged

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `spectral_caustics_128x128_step` | ≤ 1.5 | — | target | ms **p99** over 120 samples (was a 3.0 ms median of 7) |
| `caustics_demo_frame_stage_timings` | ≤ 4.0 | — | target | ms p99: tank step + RGB map + bakes + mesh + encode, one animated frame |
| `caustics_still_frame_skips_rebake` | 0 | 0 | target | texture re-bakes on a frame where the surface and inputs are unchanged |
| `caustics_map_steady_state_allocations` | 0 | 0 | target | heap allocations per `eval_spectral` after warm-up |
| `caustics_browser_ratio` | ≤ 12.0 | — | target | scalar ceiling was 55.0 |
| `caustics_simd_browser_ratio` | ≤ 10.0 | — | target | SIMD ceiling was 55.0 |
| `caustics_frames_bit_identical_after_300_frames` | 0 | 0 | target | differing bits in maps, readouts and baked textures, before vs after |
| `caustics_interaction_p99_ms` | ≤ 17.5 | — | advisory | demo-health p99 on the reference Mac (was 19.2) |

## Scenarios to Demonstrate

- Caustics demo, drop preset: the same dancing RGB caustic net on the pool floor and the same readouts, with the frame and step readouts lower.
- Lens preset with the pool still: the frame cost falls to encode-only, because nothing is re-baked.
- The status page's caustics row showing the tightened ratio.