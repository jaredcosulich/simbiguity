---
title: "perf -- The polar aurora's live step rebuilds and re-uploads only the curtains that moved"
mode: backend
createdAt: "2026-12-30T02:33:34Z"
prefix: "perf"
source: manual
---

## Summary

The polar aurora demo is one of the slowest live simulations in the gallery. Its browser step ceiling is `aurora 45` / `aurora_simd 40` in `site/bench-budget.txt`, measured as a ratio to the same-page reference loop, while most demos sit at 3–6. Reading the code shows why. Every live step (0.16 s of simulated time, in 0.05 s substeps) ends in `sync_fjord`. That call rebuilds every curtain mesh from scratch (`build_curtain_mesh` allocates a new `Mesh`), re-bakes the curtain texture and the view-dependent water-reflection texture, and bumps one global `mesh_version`. The page's `syncSceneGpuResources` then re-uploads **every** mesh and texture in the scene, including the static fjord terrain. This plan makes the step rebuild and upload only what changed, keeping the picture identical, and tightens the ceiling so the cost cannot creep back.

## Key Decisions

- **Same picture, same physics.** The curtain simulation (`AuroraCurtainSim`) is untouched. A golden hash of the encoded frame commands, plus the mesh and texture bytes, after N live steps for both presets must stay identical before and after. `determinism_golden_matches` must also stay green.
- **Measure before cutting.** First add a native ratio test of one live step (`AuroraView::step(0.16)`) against `reference_work_loop`, and an ignored per-phase breakdown covering the sim substeps, the curtain mesh build, the curtain bake, the water bake and the readouts. The suspects below come from reading the code. None is assumed to dominate until it is measured.
- **Per-resource versions instead of one global version.** Static meshes (terrain, mountains, water plane) never change after the scene is built. Curtain meshes change every step. The water texture changes only when the eye moves or the curtain tint changes. Track a version per mesh and per texture, and expose the dirty ones to the page. A precedent is the frozen-lake incremental-tick plan, which applies the same idea to another demo.
- **Rebuild in place.** Write the curtain vertices into the existing `Mesh` buffers instead of allocating a new mesh each step, so the live step allocates nothing, matching the project's alloc-free rule.

## Implementation

### 1. Golden hash and step-cost ratio test

**File**: `crates/simbiguity-aurora-wasm/src/tests.rs`

Add `aurora_live_frame_hash_unchanged_from_golden`, which hashes the encoded commands plus all mesh and texture bytes after 30 live steps for each preset. Add `aurora_live_step_cost`, an `#[ignore = "same_run_ratio"]` test using `measure_interleaved_ratio` / `check_ratio_budget`. Add the ignored per-phase breakdown.

### 2. Rebuild curtain meshes in place

**File**: `crates/simbiguity-aurora-wasm/src/curtain_mesh.rs`

Add a `rebuild_curtain_mesh_into(&mut Mesh, …)` that overwrites the vertex buffer in place. The index buffer is fixed for a placement. `build_curtain_mesh` stays for the first build.

### 3. Dirty tracking per mesh and texture

**File**: `crates/simbiguity-aurora-wasm/src/fjord_view.rs`, `crates/simbiguity-aurora-wasm/src/scene.rs`

`refresh_fjord_visuals` marks only the curtain meshes and textures it touched. The water texture is re-baked only when `eye` or the curtain tint changed since the last bake. Replace the single bump of `mesh_version` with per-id versions, exported through `crates/simbiguity-aurora-wasm/src/lib.rs`. Give the dipole view the same treatment.

### 4. Upload only dirty resources

**File**: `site/demos/aurora/controller.js`

`syncSceneGpuResources` uploads only the ids whose version advanced. Extend `site/demos/aurora/controller.test.js` to check that a live step re-uploads curtain resources only.

### 5. Tighten the browser ceiling

**File**: `site/bench-budget.txt`

Lower `aurora` / `aurora_simd` to the measured value plus the file's usual headroom. Never raise them.

## Reused existing code

- `refresh_fjord_visuals`, `build_curtain_mesh`, `bake_curtain_texture`, `bake_water_reflection_texture` (glossary entries of the same names; `crates/simbiguity-aurora-wasm/src/fjord_view.rs`, `crates/simbiguity-aurora-wasm/src/curtain_mesh.rs`, `crates/simbiguity-aurora-wasm/src/water.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget`, `reference_work_loop` in `crates/simbiguity-core/src/timing.rs`
- `determinism_golden_matches` in `crates/simbiguity-aurora-wasm/src/determinism.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `aurora_live_frame_hash_unchanged_from_golden` | 0 | — | required | XOR of golden and new hash: picture and physics unchanged |
| `aurora_live_step_cost` | ≤ 4 | — | target | ms per 0.16 s live step on the reference machine, via the same-run ratio |
| `aurora_live_step_cost` | 0 | — | target | heap allocations per warm live step |
| `aurora_live_step_cost` | ≤ 8 | — | advisory | browser `aurora` max_ratio after tightening (today 45) |

## Scenarios to Demonstrate

- The fjord preset playing live, with only curtain resources uploaded per step
- Orbiting the camera, which re-bakes the water texture only on motion
- The dipole-bottle preset, also unchanged pixel for pixel