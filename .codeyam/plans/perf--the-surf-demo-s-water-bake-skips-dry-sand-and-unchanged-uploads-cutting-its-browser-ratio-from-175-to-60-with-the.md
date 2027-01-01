---
title: "perf -- The surf demo's water bake skips dry sand and unchanged uploads, cutting its browser ratio from 175 to 60 with the same picture"
mode: backend
createdAt: "2027-01-01T00:32:53Z"
prefix: "perf"
source: manual
---

## Summary

The surf demo still has one of the highest browser ceilings in the speed gate. After the buffer-reuse plan landed (`e1849d85`, "Surf frame buffer reuse and unchanged beach bake skipping"), `site/bench-budget.txt` allows **`max_ratio surf 175.0`** and **`surf_simd 110.0`**, against `3.0` for most demos. Only `fluids` (225) is higher. Its p95 frame is 24.4 ms in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`).

That plan removed the allocations and the beach re-bake. What is left on every frame is the water bake. `SurfView::rebuild_visuals` (`crates/simbiguity-surf-wasm/src/scene.rs`) calls `bake_water_textures_cached` (`crates/simbiguity-surf-wasm/src/water_textures.rs`) each tick. That call rewrites all three 256 × 256 water textures (albedo, metal-roughness and normal; `SURF_TEX_SIZE = 256` in `textures.rs`), which is 65,536 texels. Each texel does five bilinear field reads, `water_foam_and_dye` (procedural foam lace and fine noise) and `water_capillary_normal` (more noise). On top of that, every frame runs a whole-grid `precompute_cell_subsurface` pass and bumps the texture versions unconditionally, so the page re-uploads all three textures every frame.

This plan makes that bake cheap with a bit-identical picture, and cuts the browser ratio to **≤ 60 (plain) / ≤ 40 (SIMD)**.

## Investigation

- **The breakdown test already exists.** `surf_live_frame_cost_ratio` (`#[ignore = "same_run_ratio"]`, `scene.rs`) prints a stage-by-stage split (step, water mesh, beach bake, water bake) for the fast path against a forced full rebuild on `PresetKind::Rip`. The first implementation step re-runs it to confirm the water bake dominates *after* the buffer-reuse plan, and records the split in the plan's journal. The order of the steps below follows that measurement.
- **Dry texels do the same work as wet ones.** The beach part of the texture (where `water_depth == 0`, `foam_sim == 0` and dye is 0) still runs the foam and capillary noise, and the result may depend only on the dry-floor colour and the static bed. Step 1 confirms this by checking that dry texels' bytes are identical across 100 frames of each preset, before any skip is built on it. A dry texel whose noise still moves with `time` is not skippable, and the skip is then limited to the texels that provably are. How many texels are dry on each preset (`Rip`, and the others in `crates/simbiguity-surf-wasm/src/presets.rs`) is measured in step 1. Its share sets the expected gain from skipping them.
- **The noise is already scanline-cached.** `WaterNoiseCaches` (`water_textures.rs`) is a `const`, stack-resident set of nine `CellNoiseCache`s that avoids re-hashing a lattice cell along a scanline, so building it costs nothing. What remains is the per-texel interpolation of nine noise lookups. Any term that does not depend on `time` (the spatial part of a lookup whose time drift is only an offset, for example) is a candidate to move into `SurfTexCache` next to `z_lut`, `x_lut`, `bed_texel` and `brk_texel`. Step 1 identifies which terms qualify.
- **Uploads are unconditional.** `bump_texture_version` fires for all three water textures every frame, even when their bytes are unchanged (for example, when paused or on the metal-roughness texture of a still region). The rivers and frozen-lake plans already skip uploads by a cheap `u64` hash of the baked bytes. Surf uses the same approach.
- **SIMD lanes.** The repo's other bakes use `F64x2` lanes that are bit-identical per lane (`morphogenesis` `react_x2`, the cloth and texture SIMD paths). The surf SIMD build is 110 against 175 plain, so it already benefits somewhat. Whether the texel loop vectorises cleanly is decided in step 1 from the breakdown.

## Key Decisions

- **Bit-identical, checked every frame.** `surf_incremental_frame_matches_full_rebuild_bit_for_bit` (`scene.rs`) and `bake_water_textures_cached_matches_reference_bit_for_bit` (`water_textures.rs`) stay green unchanged. The dry-texel skip writes exactly the byte the full path would. It is computed once per static-field refresh and copied, not re-derived.
- **Static per-texel terms move into `SurfTexCache`.** Anything that depends only on texel position, bed or swell parameters is computed in `refresh_static_fields`, which already runs only when the slope or swell changes.
- **Skip uploads by evidence.** Each water texture keeps a hash of its last-uploaded bytes, and its version bumps only when that hash changes.
- **Ceilings only go down.** After re-measuring, `surf` and `surf_simd` in `site/bench-budget.txt` are lowered to the measured ratio plus the file's usual headroom. They are never raised.

## Implementation

### 1. Measure and pin the target

**Files**: `crates/simbiguity-surf-wasm/src/scene.rs`, `crates/simbiguity-surf-wasm/src/water_textures.rs`

Re-run and extend the breakdown with the time inside `water_foam_and_dye`, `water_capillary_normal` and `precompute_cell_subsurface`, plus the dry-texel count. Add `surf_water_bake_cost_ratio` (`#[ignore = "same_run_ratio"]`, `measure_interleaved_ratio` / `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`), which compares the new bake with today's `bake_water_textures_cached` kept as a test-only reference.

### 2. Cache static terms and skip dry texels

**Files**: `crates/simbiguity-surf-wasm/src/textures.rs` (`SurfTexCache`), `crates/simbiguity-surf-wasm/src/water_textures.rs`

Add a per-texel dry mask and dry bytes to `SurfTexCache`, refreshed in `refresh_static_fields`, plus any time-independent noise terms that step 1 identified. The wet-texel arithmetic is unchanged.

### 3. Hash-gated uploads

**Files**: `crates/simbiguity-surf-wasm/src/scene.rs`, `site/demos/surf/controller.js`, `site/demos/surf/controller.test.js`

Bump a water texture's version only when its byte hash changed. Add `it()` cases pinning that a paused frame uploads no water texture and that a running frame uploads only textures whose version moved.

### 4. Lanes, only if the breakdown says so

**File**: `crates/simbiguity-surf-wasm/src/water_textures.rs`

If the noise still dominates after steps 2 and 3, process texel pairs with `F64x2`, bit-identical per lane, behind the existing SIMD build.

### 5. Re-measure and lower the ceilings

**File**: `site/bench-budget.txt`

## Reused existing code

- `SurfTexCache`, `refresh_static_fields`, `bake_water_textures_cached`, `precompute_cell_subsurface`, `WaterNoiseCaches` (`crates/simbiguity-surf-wasm/src/`)
- `surf_live_frame_cost_ratio` breakdown and `surf_incremental_frame_matches_full_rebuild_bit_for_bit` (`crates/simbiguity-surf-wasm/src/scene.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)
- The byte-hash upload skip from the rivers and frozen-lake bridges, and `F64x2` from `simbiguity-math`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `bake_water_textures_cached_matches_reference_bit_for_bit` | 0 | 0 | required | differing texture bytes vs the reference bake, unchanged test |
| `surf_incremental_frame_matches_full_rebuild_bit_for_bit` | 0 | 0 | required | differing frame, mesh and texture bytes, unchanged test |
| `surf_water_bake_cost_ratio` | ≤ 0.35 | — | target | new water bake ÷ today's, Rip preset, native same-run ratio |
| `surf_live_frame_cost_ratio` | ≤ 0.25 | — | target | whole live frame ÷ forced full rebuild (today's bound is 0.5) |
| `surf_paused_frame_uploads_no_water_texture` | 0 | 0 | target | water texture version bumps on a paused frame |
| `surf_browser_ratio` | ≤ 60 | — | advisory | `max_ratio surf` after re-measure (today 175) |
| `surf_browser_ratio` | ≤ 40 | — | advisory | `max_ratio surf_simd` after re-measure (today 110) |

## Scenarios to Demonstrate

- The Rip preset running, with the per-stage breakdown before and after showing the water bake shrinking
- The surf paused: no water texture re-uploads
- A high, long-period swell on a steep beach (the most wet texels), which is the worst case for the new path and still identical to the full bake