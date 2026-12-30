---
title: "perf -- The surf demo's frame reuses its buffers and re-bakes the beach only when the sand changed"
mode: backend
createdAt: "2026-12-30T11:07:57Z"
prefix: "perf"
source: manual
---

## Summary

The surf demo should advance each frame without rebuilding everything from scratch. Today every frame allocates a new water mesh, recomputes its fixed triangle indices, and bakes all five 256 × 256 textures into fresh buffers, including the two beach textures that change only when sand gets wet. The page then re-uploads every texture. The surf demo's browser ceiling is the highest unplanned one in `site/bench-budget.txt` (`max_ratio surf 350.0`, `surf_simd 220.0`), and its p95 frame is 24.4 ms in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`). This plan makes a warm frame allocation-free, reuses the fixed index buffer, and skips the beach bake when its inputs did not change. The picture stays bit-identical.

## Investigation

- `crates/simbiguity-surf-wasm/src/scene.rs` `SurfView::step` runs the sim in 0.2 s chunks, then calls `rebuild_visuals(false)` every frame. `rebuild_visuals` calls `build_water_mesh` (a new `Mesh`), `build_spray_offsets`, `build_buoy_offsets`, `bake_beach_textures` and `bake_water_textures`, and bumps `mesh_version`.
- `crates/simbiguity-surf-wasm/src/geometry.rs` `build_water_mesh` allocates `positions`, `vertices`, `surface` and `indices` each call (`Vec::with_capacity(w * h * 6)`, `(w-1)(h-1)*6` indices). The indices depend only on the grid size.
- `crates/simbiguity-surf-wasm/src/textures.rs` `bake_beach_textures` allocates `albedo_px`/`mr_px` (`vec![0u8; res*res*4]`), and `bake_water_textures` allocates three more. `SURF_TEX_SIZE` is 256, so that is about 1.3 MB of fresh buffers per frame.
- `site/demos/surf/controller.js` `uploadSceneTextures` uploads every texture each frame, while `syncSceneMeshes` is version-gated. The lava plan already queued here adds the same texture-version split for lava, following the quakes bridge's `quakes_texture_version`.
- The completed plan "SIMD builds of the surf, avalanche and rivers demos run no slower than their plain builds" dealt with the SIMD build being slower than the plain one. It did not touch this per-frame visual cost, and both ceilings are still at 350 / 220.

## Key Decisions

- **Measure first.** Add a native breakdown of the sim step, the water mesh, the spray/buoys, the beach bake and the water bake on the `Rip` preset. Fix whatever dominates, starting with the water bake and mesh.
- **Bit-identical output.** For a scripted run, encoded frame words, mesh bytes and texture bytes must equal the current full rebuild. `determinism_golden_matches` in `crates/simbiguity-surf-wasm/src/determinism.rs` stays green unchanged.
- **Skip only by evidence.** The beach textures are re-baked only when their inputs change: wet-sand and dye fields, sun direction, or bathymetry. Detect that with a fingerprint of those slices. The water textures and mesh really change every frame, so they get buffer reuse, not skipping.
- **Ceilings only go down.** After the fix, `surf` and `surf_simd` move to the new measurement plus the file's usual headroom.

## Implementation

### 1. Native cost test and breakdown

**File**: `crates/simbiguity-surf-wasm/src/scene.rs`

Add `surf_warm_frame_allocates_nothing` (use the counting-allocator pattern from `warm_step_allocates_nothing` in simbiguity-wind and simbiguity-stigmergy). Add an ignored `same_run_ratio` test, `surf_live_frame_cost_ratio`, built on `measure_interleaved_ratio` / `check_ratio_budget`, comparing the new frame with a forced full rebuild. Print the per-stage breakdown.

### 2. Reuse mesh and texture buffers

**Files**: `crates/simbiguity-surf-wasm/src/geometry.rs`, `crates/simbiguity-surf-wasm/src/textures.rs`

Have `build_water_mesh` write into the existing mesh's vectors in the scene slot and build the index list once. The bakes write into `scene.textures[id].pixels` in place.

### 3. Skip unchanged beach bakes and export a texture version

**Files**: `crates/simbiguity-surf-wasm/src/scene.rs`, `crates/simbiguity-surf-wasm/src/lib.rs`, `site/demos/surf/controller.js`

Fingerprint the beach-bake inputs and skip the bake when they are unchanged. Export `surf_texture_version` with a per-texture revision. `uploadSceneTextures` uploads only revised textures. Extend `site/demos/surf/controller.test.js` with a test titled `skips_beach_upload_when_sand_unchanged`, under a `//` description comment, pinning no beach texture upload on a frame whose sand did not change.

### 4. Re-measure and lower the ceilings

**File**: `site/bench-budget.txt`

Lower `surf` and `surf_simd` to the measured ratio plus headroom.

## Reused existing code

- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `syncSceneMeshes`, `uploadSceneTextures` in `site/demos/surf/controller.js`
- `determinism_golden_matches` in `crates/simbiguity-surf-wasm/src/determinism.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `determinism_golden_matches` | 0 | 0 | required | golden unchanged; bit-identical picture |
| `surf_warm_frame_allocates_nothing` | 0 | 0 | target | heap allocations in a warm frame |
| `surf_live_frame_cost_ratio` | ≤ 0.5 | — | target | new frame ÷ full rebuild, Rip preset |
| `skips_beach_upload_when_sand_unchanged` | 0 | 0 | target | beach uploads on an unchanged frame |
| `surf_zone_128x128_step` | ≤ 3.0 ms | — | target | existing native step budget still holds |
| `surf_browser_ratio` | ≤ 175 | — | advisory | browser ratio, half of today's 350 ceiling |

## Scenarios to Demonstrate

- A stage-by-stage before/after cost table for one surf frame
- The Rip preset frame identical byte for byte before and after