---
title: "perf -- The lava demo's live step rebakes and re-uploads only what the flow changed"
mode: backend
createdAt: "2026-12-30T04:45:33Z"
prefix: "perf"
source: manual
---

## Summary

The lava demo makes the viewer wait for work that mostly changes nothing. Every live tick (every 220 ms, `LIVE_STEP_INTERVAL_MS` in `site/demos/lava/controller.js`), `LavaView::advance_seconds` steps the flow and then `sync_visuals` in `crates/simbiguity-lava-wasm/src/scene.rs` redoes everything visual from scratch. It builds a new glow mesh, invalidates and rebuilds the whole terrain clipmap, re-sends the terrain (`buf.terrain_sent = None`), re-bakes both 128 × 128 RGBA textures into fresh `Vec`s (`bake_lava_textures` in `crates/simbiguity-lava-wasm/src/textures.rs`), and bumps `mesh_version`. The page then re-uploads every mesh and every texture (`syncSceneMeshes` and `uploadSceneTextures`). This happens even after the vent is shut and the front has frozen, when the picture is static. The browser ceiling is `lava 20` / `lava_simd 15` in `site/bench-budget.txt`, against 3 for most demos. This plan makes each tick rebuild and re-upload only what the flow changed, with identical pictures.

## Key Decisions

- **Same picture, bit for bit.** For a scripted sequence of ticks, the incremental path's encoded frame words, mesh bytes and texture bytes equal a forced full rebuild on every tick. `determinism_golden_matches` and `lava_view_fingerprints_are_bit_deterministic_and_compare_shows_contrast` stay green unchanged.
- **Skip by evidence, not by guess.** Fingerprint the flow fields that feed the visuals (thickness, temperature and crust per cell, both flows) after each step. Unchanged fields skip the glow-mesh build, clipmap update and texture bake entirely. Changed fields redo them. A finer per-tile dirty region is in scope only if profiling shows the bake still dominates on an active flow.
- **Separate versions for meshes and textures.** Add a texture version (with per-texture ids if needed) next to `mesh_version`, so the page re-uploads only what moved. The quakes bridge already exports a separate `quakes_texture_version`, so this follows an existing pattern.
- **Reuse buffers.** The bake writes into the existing `tex.pixels`, and the glow mesh reuses its vertex `Vec`s, so a warm tick does not allocate.

## Implementation

### 1. Native cost test

**File**: `crates/simbiguity-lava-wasm/src/tests.rs`

Add `lava_live_tick_cost_ratio` (`#[ignore = "same_run_ratio"]`, via `measure_interleaved_ratio` / `check_ratio_budget`). It compares one `advance_seconds(8.0)` on a stalled flow against the same tick with a forced full rebuild. Add an ignored breakdown that prints the time for the step, glow mesh, clipmap, bake and lighting on both an active and a stalled flow.

### 2. Change detection and buffer reuse

**Files**: `crates/simbiguity-lava-wasm/src/scene.rs`, `crates/simbiguity-lava-wasm/src/textures.rs`

`sync_visuals` compares the visual-input fingerprint and skips unchanged work. `bake_lava_textures` writes in place.

### 3. Texture version export and page upload

**Files**: `crates/simbiguity-lava-wasm/src/lib.rs`, `site/demos/lava/controller.js`

Export the texture version. `refreshFrame` uploads textures only when it changes. Extend `site/demos/lava/controller.test.js` with an `it()` pinning "no texture upload on an unchanged tick".

### 4. Re-measure and lower the ceilings

**File**: `site/bench-budget.txt`

Lower `lava` and `lava_simd` to the measured value plus the file's usual headroom.

## Reused existing code

- `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `uploadSceneTexturesPreservingAtlas` in `site/js/terrain-atlas-stream.js`
- `syncSceneMeshes` in `site/demos/lava/controller.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lava_incremental_visuals_match_full_rebuild` | 0 | — | required | differing frame, mesh and texture bytes over a scripted vent-open → shut → stall run |
| `lava_live_tick_cost_ratio` | ≤ 0.25 | — | target | stalled-flow tick / forced-full-rebuild tick |
| `lava_unchanged_tick_bumps_no_version` | 0 | — | target | mesh plus texture version bumps on a stalled-flow tick (the page uploads only on a bump) |
| `lava_live_tick_cost_ratio` | ≤ 8 | — | advisory | browser `lava` max_ratio after tightening (today 20) |

## Scenarios to Demonstrate

- An erupting basalt flow (every tick still rebuilds)
- A shut vent with a frozen front (ticks become nearly free)
- Basalt vs andesite side by side (two flows, partial change)