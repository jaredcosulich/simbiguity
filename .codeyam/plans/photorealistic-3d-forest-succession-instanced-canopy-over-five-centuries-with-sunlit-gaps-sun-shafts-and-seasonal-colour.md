---
title: "Photorealistic 3D forest succession: instanced canopy over five centuries with sunlit gaps, sun shafts and seasonal colour"
mode: ui
createdAt: "2026-12-15T13:54:14Z"
source: manual
---

## Summary

`site/demos/forest/` runs the individual-based JABOWA/SORTIE gap model (`simbiguity_plants::Forest`) behind a hand-drawn isometric Canvas2D stand (`site/demos/forest/stand-view.js`, `getContext("2d")`). The sibling `garden` demo already renders `simbiguity-plants` in full PBR through `simbiguity-render` and `WebGL2Executor`, and `simbiguity-plants-wasm` already links `simbiguity-render` with the `outdoor` feature. This plan swaps the isometric canvas for a photoreal, orbitable 3D stand that you can scrub across 500 years. Every living tree becomes one instance, with a species-specific crown shape (Scots pine cone, birch narrow ovoid, oak/maple/beech broad dome) sized from the engine's own `height_m`, `crown_radius_m` and `crown_base_m`. The canopy casts real sun shadows, so gaps let pools of light reach a floor whose brightness matches the engine's Beer–Lambert `floor_light_grid`. Low sun through light haze shows sun shafts in the gaps. A season dial turns the deciduous crowns from spring green through autumn yellow, orange and red (from the engine's PROSPECT-style `seasonal_pigments`) to bare winter branches, and the pines stay green. Users still pick presets (succession, storm gap, plantation), scrub years, drop windthrow storms, fell trees by clicking, and read basal-area and self-thinning charts. The engine's physics is unchanged: the bridge reads `Forest` output, and rendering never feeds back.

## Key Decisions

- **No change to `simbiguity-plants` physics.** The 3D view reads `Forest::trees()` and `Forest::fallen_trees()`, plus `Forest::pack_instances` (`FOREST_INSTANCE_STRIDE = 10` floats per tree), `Forest::floor_light_grid()`, `Forest::canopy_height_at()` and `Forest::year()`. Seasonal colour reads the existing `seasonal_pigments` and `model_leaf_optics`. The season dial is view-only: gap-model years have no day-of-year, so changing the season never touches the simulation. This keeps the stepping and scrubbing fingerprints bit-identical with or without 3D.
- **Extend the existing bridge (`simbiguity-plants-wasm`) instead of adding a crate.** The bridge already depends on `simbiguity-render` (`features = ["std", "outdoor"]`), `simbiguity-sky` (sun position) and `simbiguity-texture`. It also has `ForestView` with keyframe snapshots for instant `plants_forest_set_year` scrubbing. A new `forest_scene.rs` sits beside `scene_build.rs` (the garden). Alternative considered: a separate `simbiguity-forest-wasm`. Rejected because it would duplicate `ForestView` and the tree meshes.
- **Instanced crowns per species via `InstanceSet`.** Use one `InstanceSet` per (species, crown shape) plus one shared trunk set, so 7 species give at most 8 instanced draws whatever the stand density. Each instance's transform is built from engine numbers:
  - Trunk: a cylinder scaled to `height_m` and DBH.
  - Crown: a unit mesh stretched to `crown_radius_m` across and `(height_m − crown_base_m)` tall, lifted to `crown_base_m`. Shapes are cone (pine), narrow ovoid (birch), broad ellipsoid (oak, beech) and rounded dome (maple, apple).
  - Tint: suppressed trees (`light` low, `stress_years` high) get a sparser, yellower crown through `InstanceTransform::tint`.
  - LOD and impostors: screen-size `LodLevel`s plus an octahedral `Impostor` keep a 60 × 60 m stand of several thousand stems within budget.
- **Gaps of light need instanced shadow casters, a small renderer addition.** Today `shadow_pass::draw_casters` draws only `scene.nodes`, so `InstanceSet` crowns and trunks cast no sun shadow. Without casters there are no sunflecks and no shafts. This plan adds instanced depth drawing for `InstanceSet`s to the sun's cascaded shadow pass (`Program::Depth` with the `InstancedXform` vertex path), gated by an `InstanceSet::casts_shadow` flag that defaults to `false` so existing demos render bit-identically. The queued wildfire canopy plan needs the same capability, so it is shared rather than forest-specific.
  - Alternative considered: projecting the engine's floor-light grid as a light cookie through `projector.rs`. Rejected as the only mechanism because the cookie cannot shade other crowns or the froxel shafts. The engine grid is still used for the floor (next bullet).
- **The floor shows the engine's truth.** The floor's understory and litter albedo and moss/seedling density come from `floor_light_grid()` (`I/I₀ = exp(−k·LAI)`), uploaded as a small linear texture. So even under overcast sky the floor brightness matches the model, and the shadow-mapped sun adds sunflecks on top.
- **Sun shafts come from existing froxel media.** The scene uses a thin `Medium::fog` haze (σs ≈ 0.01–0.02 /m) so the froxel march (`media.rs`, `Froxels`), which reads the sun's shadow map, lights only the columns under gaps. The `Motes` dust specks from `crates/simbiguity-render-wasm/src/air_scene.rs` sparkle inside the beams. Plus `Look::realistic()`, `SkyIbl` and `ScreenGi`.
- **Time-lapse reuses existing scrubbing.** The year slider calls `plants_forest_set_year` (keyframe snapshots plus deterministic replay). Play mode steps 1–10 years per animation frame. Fallen logs (`FallenTree`, `fall_angle_rad`) are drawn as mossy cylinders lying in the gap, and their `fell_year` decides how far they have decayed (presentation only).
- **The 2D charts stay.** `plots.js` (basal area by species, Yoda −3/2 self-thinning) stays Canvas2D beside the 3D viewport.

## Implementation

### 1. Instanced shadow casters in `simbiguity-render`

**File**: `crates/simbiguity-render/src/scene.rs`

Add `pub casts_shadow: bool` (default `false`) to `InstanceSet`, with a doc comment that explains sunflecks.

**File**: `crates/simbiguity-render/src/shadow_pass.rs`

Extend `draw_casters` and `caster_bounds` so each shadow-casting `InstanceSet` is drawn instanced into the sun cascades, and frustum-culled against the cascade frustum. Size the depth-pass instance buffer by LOD, using the coarsest LOD in the shadow pass to save cost. Add a depth variant of `site/js/shaders/instanced_xform.vert` (paired with `site/js/shaders/depth.frag`) and register it in `site/js/webgl2-executor.js`'s program table. This is a thin shader change only, reading the existing `INSTANCE_TRANSFORM_STRIDE` layout.

Tests:
- With `casts_shadow = false` the command stream is unchanged (golden equality with the current encoder).
- One instanced cube above a ground plane produces exactly one extra instanced depth draw per cascade.

### 2. Forest 3D scene builder in the plants bridge

**New file**: `crates/simbiguity-plants-wasm/src/forest_scene.rs` (new)

`ForestScene` owns a `Scene` and an `OrbitCamera`, and has these parts:
- `build_crown_meshes()`: cone, ovoid, ellipsoid and dome unit meshes, each with two LODs.
- `sync_instances(&Forest)`: decodes `pack_instances` into per-species `InstanceTransform`s.
- `sync_floor(&Forest)`: turns `floor_light_grid` into an R8 texture that modulates the litter/moss `Material`.
- `apply_season(day_of_year, temp_c)`: for each `SpeciesKind`, calls `seasonal_pigments(&kind.species(), …)` and `model_leaf_optics`. It sets the crown `Material` albedo to `reflectance_rgb`, `transmission_diffuse` for back-lit leaves, and scales crown size by `leaf_fraction`. Deciduous crowns at `leaf_fraction < 0.05` switch to a bare-branch mesh.
- `apply_sun(…)`: sun direction from the shared `apply_lighting_and_sky` helper in `scene_build.rs`, with `Shadow` on the sun, `Medium::fog` haze, `Motes`, and `Look::realistic()`.
- `encode(width, height)` → `encode_frame`.

**File**: `crates/simbiguity-plants-wasm/src/forest.rs`

`ForestView` gains an `Option<ForestScene>` that is built lazily on the first 3D call, so the 2D-only native tests stay unchanged. Every step and `set_year` marks instances dirty.

### 3. Forest 3D C-ABI exports

**File**: `crates/simbiguity-plants-wasm/src/forest_abi.rs`

Add these exports:
- `plants_forest_encode(h, w, h)` and `plants_forest_commands_ptr`/`_len`.
- `plants_forest_orbit` and `plants_forest_zoom`.
- `plants_forest_set_season(h, day_of_year, temp_c)`.
- `plants_forest_pick(h, ndc_x, ndc_y)`: ray-picks the ground plane and returns the `(x, z)` used by the existing `plants_forest_fell_at` and `plants_forest_storm`.
- `plants_forest_mesh_*` and `plants_forest_texture_*` upload accessors, mirroring `lava_mesh_*` and `lava_texture_*` in `crates/simbiguity-lava-wasm/src/lib.rs`.
- `plants_forest_fingerprint`.

Regenerate `site/js/engines/plants.exports.js` with `cargo run -p xtask -- exports`, and update `api/simbiguity-plants-wasm.txt`.

### 4. Browser viewport

**File**: `site/demos/forest/demo.js`

Create `WebGL2Executor.create(gl)` on a `webgl2` canvas, bind `bindOrbitZoom` (`site/js/orbit-input.js`), and add a tool toggle: Orbit / Fell tree / Drop storm, which calls the pick export and then the existing ABI. Add a play/pause time-lapse with a year scrubber (0–500) and a season dial (Spring 120 / Summer 185 / Autumn 288 / Winter 350, plus a free slider).

**File**: `site/demos/forest/stand-view.js`

Retire the isometric painter, keep only pure helpers still used by the HUD, and update `site/demos/forest/stand-view.test.js`.

**File**: `site/js/plants-bridge.js`

Add thin wrappers for the forest 3D exports, with tests in `site/js/plants-bridge.test.js`.

**File**: `site/demos/forest/index.html` and `site/demos/forest/demo.toml`

Swap in the 3D canvas, update the blurb ("photoreal 3D stand, sun shafts through gaps, seasonal colour"), and refresh `site/demos/forest/thumb.png`.

### 5. Budgets, realism and timing registration

**File**: `site/pkg-budget/simbiguity_plants_wasm.txt`

The scalar budget is 425000, and the v0.2.0 baseline cap in `site/pkg-baseline.txt` is 439183 (baseline 399258 × 1.1). Measure after the change, add a `# reason:` line, and set the new budget. If it lands above 439183, add an `approve simbiguity_plants_wasm.wasm <bytes> # <reason>` line (and the same for `.simd.wasm`) to `site/pkg-baseline.txt` rather than trimming features.

**File**: `crates/simbiguity-plants-wasm/timing-inventory.toml` (new)

Register `forest_canopy_frame_pacing` (kind `RealtimeBudget`). The test lives in `crates/simbiguity-plants-wasm/src/forest_tests.rs` as `#[ignore = "realtime_budget"]`, uses `simbiguity_core::timing::FramePacingStats`, and asserts raw p99/max ≤ 16.7 ms for step + encode at 2560 × 1440 during a 10-year-per-frame time-lapse of the Succession preset at its densest year. The crate holding it is picked up automatically by `repo-rules`' `realtime-budget-crates` discovery.

**File**: `xtask/src/realism_demos.rs` and `site/realism-floor.txt`

Register a `forest` canonical demo (Storm Gap preset, year 260, low-sun camera), and add `xtask/Cargo.toml` → `simbiguity-plants-wasm`. Set floors for `clipped`, `crushed` and `floating_objects 0` only. Do not set a FLIP floor yet: the path-traced reference (`trace`) does not draw `InstanceSet`s, so FLIP against it is not meaningful for an instanced canopy. Record that as an advisory note in the floor file.

**New file**: `changelog.d/forest-3d-canopy.md` (new). Update `crates/simbiguity-plants/capabilities/individual-based-forest-gap-dynamics-and-ecological-succession.toml` to mention the 3D view. Add `crates/simbiguity-render/capabilities/instanced-shadow-casters-sunflecks-through-canopies.toml` (new).

## Reused existing code

- `Forest` and its accessors (`trees`, `fallen_trees`, `pack_instances`, `floor_light_grid`, `canopy_height_at`, `light_at`, `year`), plus `beer_lambert_light`, from `crates/simbiguity-plants/src/forest.rs` and `crates/simbiguity-plants/src/forest/traits.rs`.
- `ForestTree`, `FallenTree` and `FOREST_INSTANCE_STRIDE` from `crates/simbiguity-plants/src/forest/types.rs`.
- `SpeciesKind::species()` and `Species::evergreen` from `crates/simbiguity-plants/src/species.rs`.
- `seasonal_pigments`, `model_leaf_optics` and `LeafOptics::{reflectance_rgb, transmission_diffuse}` from `crates/simbiguity-plants/src/leaf_optics.rs`.
- `ForestView`, `ForestPreset` and the keyframe scrub from `crates/simbiguity-plants-wasm/src/forest.rs`; the ABI style from `crates/simbiguity-plants-wasm/src/forest_abi.rs`.
- `apply_lighting_and_sky` and `ground_material` from `crates/simbiguity-plants-wasm/src/scene_build.rs`; `build_tree_wood_mesh` and `build_ground_mesh` from `crates/simbiguity-plants-wasm/src/meshes.rs`.
- From `crates/simbiguity-render/src/lib.rs`: `InstanceSet`, `InstanceTransform`, `LodLevel`, `Impostor`, `Medium`, `Motes`, `Shadow`, `SkyIbl`, `ScreenGi`, `Look::realistic`, `OrbitCamera`, `encode_frame`, `Ray`/`Hit` (pick).
- `draw_casters` and `casts_shadow` in `crates/simbiguity-render/src/shadow_pass.rs` (extended).
- The haze, shaft and motes pattern in `crates/simbiguity-render-wasm/src/air_scene.rs`.
- `WebGL2Executor` (`site/js/webgl2-executor.js`), `bindOrbitZoom` (`site/js/orbit-input.js`) and `site/js/plants-bridge.js`.
- `FramePacingStats` from `crates/simbiguity-core/src/timing.rs`.
- Existing-implementation survey: the forest demo is 2D isometric Canvas (`site/demos/forest/stand-view.js`). The garden 3D path (`scene_build.rs`) renders single L-system trees, not a gap-model stand. Nothing renders `Forest` in 3D. No `InstanceSet` casts shadows today (`shadow_pass::draw_casters` iterates `scene.nodes` only).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `forest_3d_one_instance_per_living_tree` | 0 | exact | required | (crown instances summed over species sets) − `Forest::trees().len()` after 200 years of Succession |
| `forest_3d_crown_spans_crown_base_to_tree_top` | 0 | ±0.01 m | required | world-space crown AABB bottom − `crown_base_m` and top − `height_m` for a planted 30 cm DBH beech |
| `forest_floor_texture_matches_beer_lambert` | 0.1353 | ±0.002 | required | uniform-canopy cell with k = 0.5, LAI = 4 → `exp(−2)`; texel value equals `beer_lambert_light(0.5, 4.0)` |
| `forest_pine_keeps_needles_in_winter` | 1.0 | exact | required | evergreen `leaf_fraction` on day 350 at 1 °C → crown scale unchanged |
| `forest_birch_bare_in_winter` | <= 0.05 | — | required | birch `leaf_fraction` on day 350 at 1 °C → bare-branch mesh selected |
| `forest_autumn_maple_redder_than_summer` | >= 1.5 | — | target | ratio of R/G of crown albedo, day 288 at 6 °C vs day 185 at 22 °C |
| `instance_set_shadow_off_is_bit_identical` | 0 | exact | required | command words differing from the pre-change encoder for a scene whose sets have `casts_shadow = false` |
| `instance_set_shadow_adds_one_depth_draw_per_cascade` | 1 | exact | required | extra instanced `Program::Depth` draws per sun cascade for one casting set |
| `forest_scrub_matches_straight_run` | 0 | exact | required | `plants_forest_fingerprint` difference between `set_year(300)` and stepping 300 years |
| `forest_3d_command_buffer_non_empty` | >= 100 | — | required | encoded `u32` words for the default frame |
| `forest_canopy_frame_pacing` | <= 16.7 | — | target | ms p99; `#[ignore = "realtime_budget"]`, 2560×1440 step + encode, densest Succession year |
| `simbiguity_plants_wasm_scalar_size_within_budget` | <= 439183 | — | target | bytes; v0.2.0 +10% cap; above it needs an `approve` line with reason |

## Scenarios to Demonstrate

- **Five centuries of succession, low summer sun**: scrub from year 0 (bare clearing) through a dense birch and pine thicket (year 30) to a tall, shaded beech cathedral (year 400). Sun shafts thin as the canopy closes.
- **Storm gap at golden hour**: Storm Gap preset at year 225, just after windthrow. Mossy fallen logs lie in a bright gap where shafts of light and dust motes reach a sunlit floor, while birch seedlings spring up only inside the light pool.
- **Autumn colour across species**: season dial at day 288. Maple crowns go red, birch golden, beech copper, and Scots pine stays dark green, orbited from above the canopy.
- **Winter stand from below**: day 350, camera on the forest floor looking up through bare deciduous branches at evergreen pines and a pale winter sky.
- **Self-thinning plantation**: Plantation preset time-lapse showing crowded even-aged birch dying back, with the Yoda −3/2 chart beside the 3D view.