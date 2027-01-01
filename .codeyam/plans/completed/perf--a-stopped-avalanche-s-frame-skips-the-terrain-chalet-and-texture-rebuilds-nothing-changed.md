---
title: "perf -- A stopped avalanche's frame skips the terrain, chalet and texture rebuilds nothing changed"
mode: backend
createdAt: "2026-12-30T11:07:40Z"
prefix: "perf"
source: manual
---

## Summary

Once an avalanche has come to rest, the demo should stop redoing work that only a moving avalanche needs. Today every frame invalidates and fully rebuilds the terrain clipmap, forces the whole terrain to be re-sent, rebuilds the chalets and powder-cloud meshes, and bakes the 256 × 256 terrain texture into a fresh buffer, whether or not any snow moved. Its browser ceilings are `max_ratio avalanche 95.0` / `avalanche_simd 75.0` in `site/bench-budget.txt` (the second-highest unplanned), with a p95 frame of 23 ms in `site/status/history/v0.6.0.jsonl`. This plan rebuilds each visual only when its inputs changed and makes the warm path allocation-free, with a bit-identical picture.

## Investigation

- `crates/simbiguity-avalanche-wasm/src/scene.rs` `step_seconds` steps the field in 0.25 s chunks and then calls `rebuild_visuals` every frame. `rebuild_visuals` replaces the powder mesh (`build_powder_cloud_mesh`) and the chalets mesh (`build_chalets_mesh`), calls `clipmap.invalidate()` and `update_layered` on the terrain, sets `self.buf.terrain_sent = None` (forcing a terrain re-send), runs `bake_terrain_texture` and `update_powder_medium`, and bumps `mesh_version`.
- `crates/simbiguity-avalanche-wasm/src/geometry.rs` `build_chalets_mesh` depends on chalet damage, which changes only while flow reaches the chalets. `crates/simbiguity-avalanche-wasm/src/textures.rs` `bake_terrain_texture` writes the deposit/flow colours of a 256² texture (`TERRAIN_TEX_SIZE`).
- The completed SIMD plan for surf/avalanche/rivers dealt with the SIMD build being slower and left this per-frame visual path alone.
- `berm_protects_chalets_and_noop_step_is_idempotent` in `crates/simbiguity-avalanche-wasm/src/tests.rs` already covers a no-op step's state. It does not cover cost.

## Key Decisions

- **Skip by evidence.** Fingerprint the inputs of each visual after the step: flow depth and deposit for the terrain clipmap and texture, chalet damage for the chalets mesh, and powder fields for the cloud. Rebuild a visual only when its fingerprint changed. Then `invalidate()` and `terrain_sent = None` happen only when the ground really changed.
- **Moving avalanches gain too.** While snow is still moving, the chalets mesh and the far terrain rarely change. Per-tile clipmap invalidation is in scope only if the breakdown shows the full update still dominates a moving avalanche.
- **Bit-identical output.** Encoded frame words, mesh bytes and texture bytes after a scripted release, run-out and rest equal a forced full rebuild each tick. `determinism_golden_matches` in `crates/simbiguity-avalanche-wasm/src/determinism.rs` stays green unchanged.
- **Ceilings only go down.**

## Implementation

### 1. Cost test and breakdown

**File**: `crates/simbiguity-avalanche-wasm/src/tests.rs`

Add an ignored `same_run_ratio` test, `avalanche_rest_frame_cost_ratio`, using `measure_interleaved_ratio` / `check_ratio_budget`. It compares a frame on a deposited, stopped avalanche with the same frame under a forced full rebuild. Add a breakdown that prints the step, clipmap, chalets, powder, bake and medium times, both moving and at rest.

### 2. Fingerprints and conditional rebuilds

**File**: `crates/simbiguity-avalanche-wasm/src/scene.rs`

`rebuild_visuals` keeps the last fingerprint per visual and skips unchanged ones. User inputs (`trigger_slab_at`, `place_berm_at`) mark everything dirty, as today.

### 3. Reuse buffers and export a texture version

**Files**: `crates/simbiguity-avalanche-wasm/src/textures.rs`, `crates/simbiguity-avalanche-wasm/src/lib.rs`, `site/demos/avalanche/controller.js`

Bake in place into the existing pixels. Add `avalanche_texture_version` beside `avalanche_mesh_version`, and upload the terrain texture only when it changes.

### 4. Re-measure and lower the ceilings

**File**: `site/bench-budget.txt`

Lower `avalanche` and `avalanche_simd` to the measured ratio plus headroom.

## Reused existing code

- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `avalanche_mesh_version` in `crates/simbiguity-avalanche-wasm/src/lib.rs`
- The same skip-by-fingerprint approach as the queued lava and frozen-lake plans

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `determinism_golden_matches` | 0 | 0 | required | avalanche golden unchanged |
| `avalanche_rest_frame_cost_ratio` | ≤ 0.2 | — | target | rest frame ÷ forced full rebuild |
| `berm_protects_chalets_and_noop_step_is_idempotent` | 0 | 0 | required | failures; chalet protection and no-op step unchanged |
| `avalanche_browser_ratio` | ≤ 45 | — | advisory | browser ratio, under half of today's 95 ceiling |

## Scenarios to Demonstrate

- A stopped avalanche whose frame cost drops to the bare step
- A fresh release still updating the terrain and chalets every frame