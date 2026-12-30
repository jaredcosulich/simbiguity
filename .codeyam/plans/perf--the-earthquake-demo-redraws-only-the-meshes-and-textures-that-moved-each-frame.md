---
title: "perf -- The earthquake demo redraws only the meshes and textures that moved each frame"
mode: backend
createdAt: "2026-12-30T04:45:33Z"
prefix: "perf"
source: manual
---

## Summary

The earthquake demo rebuilds and re-uploads almost its whole scene every frame, including frames where nothing is shaking. On every sync, `QuakesView3d::sync_fault` in `crates/simbiguity-quakes-wasm/src/scene3d/sync.rs` re-quantizes the fault stress and re-bakes the 64 × 64 fault texture into a freshly allocated `Vec`, and bumps `texture_version`. `sync_waves` rewrites every terrain vertex height (or resets them to base), recomputes every terrain normal, and bumps `mesh_version`, even when `has_shaking` is false. `sync_buildings` rebuilds every building mesh from scratch and bumps `mesh_version` again. Because the versions always change, the page's `syncGpuResources` in `site/demos/quakes/components/viewport-3d.js` re-uploads every mesh and every texture each frame. The browser ceiling is `quakes 15` / `quakes_simd 7.5` in `site/bench-budget.txt`, against 3 for most demos. This plan makes each frame touch only what moved, with identical pictures.

## Key Decisions

- **Same picture, bit for bit.** Over a scripted run of the OFC, Triangulate and buildings scenes, the encoded frame words and every mesh and texture byte must equal what today's always-rebuild code produces. `determinism_golden_matches` and `sync_view3d_ofc_and_triangulate_update_meshes` stay green.
- **Version counters only move on real change.** The fault texture is re-baked only when the quantized stress or the flash values differ from the last bake (compare the `u16` stress and the flash slice). Terrain heights and normals are recomputed only while shaking, and reset once when shaking stops. A building mesh is rebuilt only when its clamped sway changes.
- **Upload per item, not per scene.** Split the single mesh version into per-mesh dirty flags (or per-mesh versions) exposed through the bridge, so the page uploads only the meshes that changed. This matters most for the terrain, the largest mesh.
- **No allocation in a warm frame.** The fault bake writes into the existing `tex.pixels`, and `build_building_mesh` gets an in-place variant that writes into the existing vertex buffer.

## Implementation

### 1. Native cost test and breakdown

**File**: `crates/simbiguity-quakes-wasm/src/scene3d/mod.rs` tests, or `crates/simbiguity-quakes-wasm/src/scene3d/sync_tests.rs` (new) if the file is at its size guidance

Add `quakes_quiet_frame_cost_ratio` (`#[ignore = "same_run_ratio"]`). It compares a frame with no shaking against a forced full rebuild. Add an ignored per-part timing print covering fault bake, terrain heave and normals, rings, and buildings.

### 2. Dirty tracking in the 3D sync

**Files**: `crates/simbiguity-quakes-wasm/src/scene3d/sync.rs`, `crates/simbiguity-quakes-wasm/src/sync_3d.rs`

Change detection and in-place rebuilds as above.

### 3. Per-mesh change export and page upload

**Files**: `crates/simbiguity-quakes-wasm/src/ffi_3d.rs`, `site/demos/quakes/components/viewport-3d.js`

The page uploads only changed meshes and textures. Extend `site/demos/quakes/components/components.test.js` with an `it()` showing that a quiet frame uploads nothing.

### 4. Re-measure and lower the ceilings

**File**: `site/bench-budget.txt`

## Reused existing code

- `quakes_mesh_version`, `quakes_texture_version` in `crates/simbiguity-quakes-wasm/src/ffi_3d.rs`
- `quantize_stress_u16`, `stress_to_rgba` in `crates/simbiguity-quakes-wasm/src/scene3d/textures.rs`
- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `quakes_incremental_sync_matches_full_rebuild` | 0 | — | required | differing frame, mesh and texture bytes over a scripted OFC + Triangulate + buildings run |
| `quakes_quiet_frame_cost_ratio` | ≤ 0.2 | — | target | quiet frame / forced-full-rebuild frame |
| `quakes_quiet_frame_bumps_no_version` | 0 | — | target | mesh plus texture version bumps on a quiet frame (the page uploads only on a bump) |
| `quakes_quiet_frame_cost_ratio` | ≤ 6 | — | advisory | browser `quakes` max_ratio after tightening (today 15) |

## Scenarios to Demonstrate

- The OFC fault between slips (quiet frames)
- A rupture flash with wavefronts sweeping the valley (shaking frames)
- The three buildings swaying, then settling