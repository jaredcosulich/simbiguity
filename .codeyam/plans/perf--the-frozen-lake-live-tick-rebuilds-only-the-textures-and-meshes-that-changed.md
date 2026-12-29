---
title: "perf -- The frozen-lake live tick rebuilds only the textures and meshes that changed"
mode: backend
createdAt: "2026-12-29T23:18:54Z"
prefix: "perf"
source: manual
---

## Summary

The frozen-lake demo moves its lake forward about a third of a day every 0.42 seconds, and each of those ticks currently causes one of the biggest WebAssembly costs of any demo. Its browser ratio ceilings in `site/bench-budget.txt` are `frozen-lake` 675 (the highest plain-build ceiling of all 78 demos) and `frozen-lake_simd` 125. Reading `IceView::advance_days` in `crates/simbiguity-ice-wasm/src/scene.rs` suggests why. The physics in a tick is modest: one lake-column step, up to 24 walker steps, and up to 16 steps of a 32×32 sea-ice pack (`PACK_N = 32`). But every tick then calls `rebuild_visuals`, which regenerates the scene's textures and meshes whether or not anything they show has changed. This plan measures where a tick's time goes, makes the visual rebuild incremental (redo only what the tick changed), and keeps every texture and mesh byte-identical to a full rebuild.

## Key Decisions

- **Measure before changing.** Step 1 times one tick natively, split into column, walker, pack and `rebuild_visuals`, and also with the per-export browser probe. If `rebuild_visuals` is not the dominant cost, the plan follows the measured hot spot instead, and the Summary's suspicion is recorded as ruled out.
- **Incremental means dirty flags on inputs, never approximation.** Each texture or mesh records the inputs it was built from: ice and snow thickness bins, salinity, the column profile, and the pack fields. It is rebuilt only when those inputs differ. The output must be byte-identical to a full rebuild, proven by hashing every texture's pixels and every mesh's buffers after a scripted 20-tick run. This rules out a cheaper picture.
- **The walker mesh is animation, not scene geometry.** If skinning is rebuilt on the CPU every tick, keep it on its own path. The completed GPU-skinning work may already cover it, so check before changing it.
- **Budgets only get tighter.** After the change, lower `frozen-lake` and `frozen-lake_simd` to the new measurements plus headroom, and add a native same-run ratio guard so the cost cannot creep back.

## Implementation

### 1. Tick breakdown

**File**: `crates/simbiguity-ice-wasm/src/tests.rs`

Add an ignored `frozen_lake_tick_phase_breakdown` that prints ms for each phase of `advance_days(0.35)` in both lake and polar presets. Record the numbers in the journal.

### 2. Golden visuals hash

**File**: `crates/simbiguity-ice-wasm/src/tests.rs`

Add `frozen_lake_visuals_identical_to_full_rebuild`. Run a scripted sequence of ticks and control changes (weather, salinity, snow, load), then compare the hash of all texture pixels and mesh buffers against a forced full rebuild at each step.

### 3. Incremental rebuild

**File**: `crates/simbiguity-ice-wasm/src/scene.rs`

Split `rebuild_visuals` into per-asset rebuilds, each guarded by a cheap input key. Bump `mesh_version` only when a mesh actually changes, so the JS side (`site/demos/frozen-lake/controller.js`) also stops re-uploading unchanged meshes and textures. Keep the cutaway and texture builders in `crates/simbiguity-ice-wasm/src/cutaway_texture.rs` and `crates/simbiguity-ice-wasm/src/textures.rs` unchanged apart from being called less often.

### 4. Guard and budgets

**File**: `site/bench-budget.txt`

Add the ignored same-run ratio test `frozen_lake_live_tick_cost` and list it in a new `crates/simbiguity-ice-wasm/timing-inventory.toml`, or in the crate's existing inventory if one is found. Re-measure with `scripts/browser-bench-runner.js --demo frozen-lake --variants scalar,simd` and tighten both ceilings. The advisory aim is the plain-build ceiling from 675 to ≤ 170.

## Reused existing code

- `IceView::advance_days` and `rebuild_visuals` in `crates/simbiguity-ice-wasm/src/scene.rs`
- `ice_fingerprint` and the determinism helpers in `crates/simbiguity-ice-wasm/src/determinism.rs`
- `measure_interleaved_ratio`, `check_ratio_budget` in `crates/simbiguity-core/src/timing.rs`
- `scripts/browser-bench-runner.js` per-export timing

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `frozen_lake_visuals_identical_to_full_rebuild` | 0 | 0 | required | differing bytes vs a full rebuild, every scripted tick |
| `frozen_lake_live_tick_cost` | ≥ 4.0 | — | target | speedup vs the step-1 baseline tick (same machine) |
| `frozen_lake_live_tick_cost` | ≤ 8 ms | — | advisory | one live tick on the x86 reference, so it fits inside half a frame |

## Scenarios to Demonstrate

- A freshwater lake and a polar sea ticking live, identical frames before and after
- Changing salinity mid-run (forces a rebuild) vs idle ticks (rebuild skipped)
- Tightened ceilings in `site/bench-budget.txt`