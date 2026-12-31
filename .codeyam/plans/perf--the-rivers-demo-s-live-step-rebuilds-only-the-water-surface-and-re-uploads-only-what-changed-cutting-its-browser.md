---
title: "perf -- The rivers demo's live step rebuilds only the water surface and re-uploads only what changed, cutting its browser ratio from 30"
mode: backend
createdAt: "2026-12-31T12:11:46Z"
prefix: "perf"
source: manual
---

## Summary

The rivers demo is among the slowest pages in the browser speed gate. `site/bench-budget.txt` allows `max_ratio rivers 30.0` and `rivers_simd 24.0`, against `3.0` for most demos. The cause is in the bridge, not the solver, which already meets its 4 ms native budget at 256 × 256 (`river_256x256_step` in `crates/simbiguity-rivers/tests/realtime_budget.rs`). Every `rivers_step` call in `crates/simbiguity-rivers-wasm/src/lib.rs` ends with `RiversView::rebuild_visuals()` (`crates/simbiguity-rivers-wasm/src/scene.rs`), and that call does all of the following:

- builds a **new** water `Mesh` (fresh vertex, surface and index `Vec`s) even though the grid topology and index buffer never change;
- **invalidates and rebuilds the whole terrain clipmap** (`t.clipmap.invalidate(); t.clipmap.update_layered(...)`) and forces a terrain re-send (`buf.terrain_sent = None`), although clipmap heights depend only on the bed, which changes only on `breach_dam` or `set_weir`;
- re-bakes all four PBR textures (`bake_river_textures`);
- bumps the single `mesh_version`, so `syncSceneAssets` in `site/demos/rivers/controller.js` re-uploads **every** mesh **and every** texture.

This plan makes a flowing tick rebuild and re-upload only the water surface and the textures whose bytes actually changed, with identical pictures. A tick on a still scene then rebuilds nothing.

## Investigation

- **Ground heightfield inputs.** `RiversGroundHeightfield::sample_state` (`crates/simbiguity-rivers-wasm/src/ground.rs`) reads `bed` for height and `max_submerged` plus `depth` for the layer weights (`wetness`, `flow`, `moisture`, `sediment`). So clipmap *heights* change only with the bed. Layer *weights* do change as water moves, and that update can be split from the height rebuild.
- **Wet-bank history.** `update_submerged_history(…, 0.992)` decays every step, so wet-bank texels drift continuously on a flowing scene. Once quantised to the `u8` the texture stores, they stop changing after a few hundred steps of a steady flow. Skipping uploads should be decided on the baked bytes, not on the float fields.
- **The quakes and lava bridges already split versions.** Quakes exports a separate `quakes_texture_version`, and the completed lava plan split mesh and texture versions. Rivers follows that same pattern.
- **Timing harness.** `measure_interleaved_ratio` and `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run ratios that hold on both arm64 and x86. The `crates/simbiguity-rivers-wasm/src/tests.rs` file already drives `view.rebuild_visuals()` natively, so a native cost test needs no browser.
- **The first implementation step measures the current split** (step / water mesh / clipmap / bake / upload bytes) on the four presets: `Valley`, `DamBreak`, `Weir` and `Crater`. The order of the later steps follows that measurement. Clipmap rebuild and full re-upload are the expected leaders, but the numbers decide.

## Key Decisions

- **Same picture, bit for bit.** For a scripted run (valley flow, dam breach, weir raise, overlay toggle), the incremental path's encoded frame words, mesh bytes and texture bytes equal a forced full `rebuild_visuals` on every tick. `crates/simbiguity-rivers-wasm/src/determinism.rs` fingerprints and the realism `hash` stay unchanged.
- **Per-asset versions.** Replace the single `mesh_version` bump with `water_mesh_version`, `terrain_version` and `texture_version`. Per-texture dirty flags are exported only if profiling shows one texture dominates. Keep `rivers_mesh_version` exported and monotone for back-compat (it becomes the max of the three), so cached pages keep working.
- **Height rebuild only when the bed changes.** `breach_dam`, `set_weir_height` and scene construction mark the terrain heights dirty. A plain `rivers_step` updates only the layer weights the clipmap already exposes, or skips them entirely when the quantised weights are unchanged.
- **Water mesh in place.** `build_water_mesh` gains an `_into(&mut Mesh)` form that overwrites the vertex and surface buffers and keeps the index buffer. A warm tick allocates nothing, which extends the repo's existing allocation-counting rule (`warm_step_allocates_nothing` pattern) to this bridge.
- **Skip by evidence.** A texture is re-uploaded only when its baked bytes differ from the last uploaded bytes (cheap `u64` hash per texture).

## Implementation

### 1. Native cost and breakdown tests

**File**: `crates/simbiguity-rivers-wasm/src/tests.rs`

- `rivers_live_tick_cost_ratio` (`#[ignore = "same_run_ratio"]`) compares one `rivers_step(1, dt)` plus visuals on the flowing `Valley` preset with the incremental path against the forced full rebuild.
- An ignored breakdown test prints per-phase times and upload bytes for all four presets.
- `rivers_incremental_visuals_match_full_rebuild` runs the bit-identity check over the scripted run.
- `rivers_warm_tick_allocates_nothing` uses the existing counting allocator pattern.

### 2. Split versions, in-place water mesh, bed-gated clipmap

**Files**: `crates/simbiguity-rivers-wasm/src/scene.rs`, `crates/simbiguity-rivers-wasm/src/geometry.rs`, `crates/simbiguity-rivers-wasm/src/textures.rs`, `crates/simbiguity-rivers-wasm/src/lib.rs`

Add `build_water_mesh_into`, the per-asset versions with their `extern "C"` getters, the bed-dirty flag set by `breach_dam` / `set_weir` / `set_manning` where those touch the bed, and per-texture byte hashes.

### 3. Page uploads only what moved

**Files**: `site/demos/rivers/controller.js`, `site/demos/rivers/step-loop.js`, `site/demos/rivers/controller.test.js`

`syncSceneAssets` tracks the three versions and uploads the water mesh, the terrain and the textures independently. Add `it()` cases pinning that a flowing tick uploads the water mesh but not the terrain, and that a still scene uploads nothing.

### 4. Re-measure and lower the ceilings

**File**: `site/bench-budget.txt`

Lower `rivers` and `rivers_simd` to the measured browser ratio plus the file's usual headroom. Never raise them.

## Reused existing code

- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)
- `build_water_mesh`, `bake_river_textures`, `update_submerged_history`, `RiversGroundHeightfield` (rivers-wasm)
- The clipmap `update_layered` (`crates/simbiguity-render/src/clipmap_layered.rs`) / `invalidate` (`crates/simbiguity-render/src/clipmap.rs`) API in the shared render crate
- The version-split pattern from the quakes and lava bridges, and `uploadSceneTextures` in `site/demos/rivers/controller.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `rivers_incremental_visuals_match_full_rebuild` | 0 | — | required | differing frame, mesh and texture bytes over the scripted valley → breach → weir → overlay run |
| `rivers_live_tick_cost_ratio` | ≤ 0.35 | — | target | flowing-valley tick (incremental) / forced-full-rebuild tick, native same-run ratio |
| `rivers_warm_tick_allocates_nothing` | 0 | — | target | heap allocations in one warm `rivers_step` + visuals |
| `rivers_live_tick_cost_ratio` | 0 | — | target | terrain re-sends on a flowing tick with an unchanged bed |
| `rivers_live_tick_cost_ratio` | ≤ 10 | — | advisory | browser `rivers` max_ratio after tightening (today 30) |
| `rivers_live_tick_cost_ratio` | ≤ 8 | — | advisory | browser `rivers_simd` max_ratio after tightening (today 24) |

## Scenarios to Demonstrate

- The valley preset flowing steadily (only the water surface re-uploads each tick)
- The dam breach (one full terrain rebuild at the breach, then incremental ticks)
- The weir with a standing hydraulic jump while the crest height is dragged (terrain rebuilds only on the drag)
- The Froude overlay toggled on a still scene (water textures only)