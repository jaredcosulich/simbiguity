---
title: "perf -- Lived-in rooms: one Age and Use control settles dust, scuffs walking lanes, wears edges, tarnishes brass and fades fabric by the window"
mode: ui
createdAt: "2026-12-21T21:22:41Z"
prefix: "perf"
order: 37
source: manual
---

## Summary

The flagship room and the house look spotless: every floorboard, chair arm and brass handle is as clean on the day the scene is built as it will ever be, and that clean look gives away that the scene is computer-generated. This plan adds a shared **lived-in layer** with two plain controls, **Age** (years) and **Use** (how heavily the room is lived in, 0 to 1). With it, dust settles on tops of shelves, mantels and picture frames and gathers in floor corners, but not where people walk. The floor is scuffed dull along the paths from the door to the chair, desk and fireplace. Painted and varnished wood wears through to paler wood on the edges hands touch. Brass shows fingerprints where it is handled and tarnish in its crevices. Curtains, upholstery and the rug fade on the side that faces the window. In the flagship room you drag Age from "new" to "100 years" and Use from "shut up" to "family home" and watch the room change. The same layer dresses every house room with no hand painting. The reference path tracer sees the same wear, so the realism board still compares like with like, and the wear costs one extra vertex attribute, so the frame budget holds.

## Key Decisions

- **Build on the weathering primitives that already exist, don't redo them.** `crates/simbiguity-texture/src/weathering.rs` (from the completed "surfaces that show their age" plan) already has cited `dust`, `edge_wear`, `rust_spread`, `fingerprints`, `scuffs_along`, `apply_weathering` and the ISO 9223 / Nazaroff `Environment` rates. Only `crates/simbiguity-render-wasm/src/aging_scene.rs` uses them, and only on single hero objects in the material library, with one hand-picked normal/curvature per object baked into a private texture. This plan makes them a **scene-wide layer** driven by real geometry and room layout.
- **Wear is a per-vertex stream, not a texture.** `site/js/shaders/pbr.frag` already declares exactly 16 samplers (`u_projMap` … `u_bakedAtlas`), the WebGL2 guaranteed limit enforced since "fit the PBR shader within 16 texture units". The lightmap atlas, the other obvious home, is 256² for the whole room (`BakeConfig::atlas_resolution`). That is roughly 5 cm a texel, and it only exists when a `.sbbake` is loaded, while the default flagship path is ReSTIR GI. A 4-byte RGBA8 attribute per vertex (`a_wear`, location 9) needs no sampler and works the same in WebGL2, WebGPU and the native reference tracer. It also costs 4 bytes × vertex count. Fine breakup inside a wear region comes from the material's own height map, which `pbr.frag` already samples (threshold the mask against it), so worn edges and scuffs look ragged rather than smeared.
- **Floors and walls get tessellated where wear varies.** The room floor is cut to a 10 cm grid and the lower 0.5 m of each wall to a 20 cm grid, so corner dust, door-threshold scuffs and window fade have vertices to live on. For the 4.8 × 4.4 m flagship floor that is about 2,100 quads, which is negligible. Props are already bevelled meshes with vertices on their edges, which is where `TriMesh::vertex_curvature` puts edge wear.
- **Channels mean the same thing for every material, so zero means no wear and the logic stays in Rust.** R = dust cover, G = worn through (edge wear + scuffs: lift toward the bare substrate, roughen, strip clearcoat), B = handling smudge (pull roughness toward 0.44), A = tint shift toward a per-material target. Rust picks the per-material targets from the catalog family: fabric goes toward a bleached, desaturated target (sun fade), brass toward the `metal::OXIDE` target (tarnish), and wood toward its bare-wood colour. They reach the shader as two per-material uniforms (`u_wearBare`, `u_wearTint`). The shader does four `mix` operations and nothing else.
- **Physics stays textbook and cited.** Sun fade uses the light-dose law of museum conservation: fade depends on cumulative exposure in lux-hours (reciprocity), and the dose to just-noticeable fade is set by ISO 105-B02 Blue Wool class (Michalski, Canadian Conservation Institute). The dose at a vertex is its daylight factor (cosine-weighted fraction of hemisphere rays that leave through a window opening) × exterior diffuse daylight (10 klx) × daylight hours × age. Dust keeps the existing Nazaroff deposition rates and is suppressed along traffic paths, because feet resuspend it. Tarnish rises with `Environment::humidity` and cavity AO. Edge wear and scuffs scale with Use × Age.
- **Traffic paths come from the room layout, not from hand-drawn lines.** A deterministic grid A* (10 cm cells, 8-connected, fixed tie-break order) runs from each door threshold to each "use point" (seat fronts, desk, fireplace hearth) around furniture footprints. The house already computes door corridors (`build_corridor_keep_out` in `crates/simbiguity-house-wasm/src/furnishing.rs`), and their centre lines become its traffic paths.
- **Changing Age or Use is cheap.** The geometric terms per vertex (up-facing, AO, curvature, daylight factor, traffic distance) are baked once into a `WearGeometry` cache. Moving a slider only recombines bytes and re-sends the wear stream, with no rays and no mesh rebuild.
- **Realism guard: the reference sees the wear too.** The native path tracer (`crates/simbiguity-render/src/trace/build.rs`) uses flat per-material BSDFs. It gets per-triangle wear-adjusted albedo/roughness (the wear averaged per triangle and quantised into at most 16 derived materials per base material). That way the FLIP floors in `site/realism-floor.txt` (flagship-room flip 0.09, detail_energy 0.04; house flip 0.15) still measure renderer error and not "the reference is cleaner".
- **Speed guard: the per-frame cost is one attribute and four mixes.** The stream is uploaded once per change, never per frame. Budgets are target/advisory per the brief.
- **Out of scope / follow-ups:** porting the material-library aging scene onto this layer; outdoor wear (moss, lichen, rain streaks) for the walkable-world plan; driving water stains from `simbiguity-moisture` sheets; per-object overrides ("this chair is the favourite"). This plan does not depend on the queued `perf--real-rooms-everywhere-...` plan, but every room that plan furnishes from the prop kit can opt in with the same call. The queued `perf--realism-scores-for-every-3d-demo-...` board will pick up the house floors automatically.

## Implementation

### 1. Lived-in parameters and the new masks (sun fade, tarnish, traffic-swept dust)

**File**: `crates/simbiguity-texture/src/weathering.rs`

Add `pub struct LivedIn { age_years: f64, use_level: f64, environment: Environment }` with `LivedIn::NEW` (age 0, identity) and doc comments that teach each term. New pure functions, each with a hand-computed test:
- `light_dose_mlux_h(daylight_factor, exterior_lux, hours_per_year, years)`
- `sun_fade(dose_mlux_h, blue_wool_class)`, monotone and 0 at 0 dose, with the just-noticeable-fade dose doubling per Blue Wool step from Michalski's BW1 value
- `tarnish(curvature, ao, humidity, age_years)`
- `traffic_suppression(distance_to_path_m, width_m)`, which multiplies `dust`
- `WearFamily` enum (VarnishedWood, PaintedWood, Metal, Fabric, Plaster, Stone), with `WearFamily::from_catalog(id)`
- `pub fn vertex_wear(family, lived_in, geo: &VertexWearGeometry, noise: &Noise) -> [u8; 4]`, which combines the existing `dust`/`edge_wear`/`scuffs_along`/`fingerprints` with the new terms into the R/G/B/A encoding above

`LivedIn::NEW` must give `[0, 0, 0, 0]` for every vertex. Re-export from `crates/simbiguity-texture/src/lib.rs`.

### 2. Traffic paths and wear-ready room shells

**New file**: `crates/simbiguity-props/src/traffic.rs`

`pub fn traffic_paths(floor: Aabb, doors: &[[f64; 2]], use_points: &[[f64; 2]], obstacles: &[Aabb], cell_m: f64) -> Result<Vec<Vec<[f64; 2]>>, PropError>` is a deterministic grid A* with string-pulled polylines. **File**: `crates/simbiguity-props/src/room/shell.rs` gives `RoomSpec` a `wear_cells: Option<(f64, f64)>` (floor cell, lower-wall cell) so `room_shell` emits the tessellated floor and skirting band. When it is `None` the output is byte-identical to today.

### 3. The wear bake in the renderer

**New file**: `crates/simbiguity-render/src/wear.rs`

`pub struct WearInputs { lived_in, traffic: Vec<Vec<[f64; 2]>>, windows: Vec<Opening>, room: Aabb, seed }` and `pub fn bake_scene_wear(scene: &mut Scene, inputs: &WearInputs) -> WearStats`. For every static node it gives the node its own mesh, reusing the mesh-cloning loop in `prepare_scene_for_bake` (`crates/simbiguity-render/src/bake/baker.rs`). It then builds one `TraceScene` and computes per world vertex:
- up-facing
- AO (8 cosine rays, 0.25 m)
- `TriMesh::vertex_curvature`
- daylight factor (16 cosine rays tested against window rectangles)
- distance to the nearest traffic path

These are cached as `WearGeometry`. `pub fn restyle_scene_wear(scene, &WearGeometry, LivedIn)` writes `Scene::mesh_wear` (new `Vec<Vec<u8>>` beside `mesh_lightmap_uvs` in `crates/simbiguity-render/src/scene.rs`, with `set_mesh_wear`/`mesh_wear`). It also writes per-material `wear_bare`/`wear_tint` on `Material`. **File**: `crates/simbiguity-render/src/trace/build.rs`: `append_scene_node` folds per-triangle mean wear into at most 16 derived materials per base material, so the reference matches.

### 4. Shaders and executors replay the stream

**File**: `site/js/shaders/mesh.vert`

Add `layout(location = 9) in vec4 a_wear` (absent means 0, so there is no wear) and pass `v_wear` through. In `site/js/shaders/pbr.frag` and `site/js/shaders/wgsl/pbr.wgsl`, after the albedo/metal-rough/height samples and before lighting, add the four `mix` operations above, thresholded against the height sample for breakup. Add the `u_wearBare`/`u_wearTint` uniforms, with no new sampler. `site/js/gl-ops.js` `createMesh` and `site/js/webgpu-executor.js` take an optional wear buffer (normalized `UNSIGNED_BYTE`). `site/js/flagship-bridge-io.js` reads it next to `lightmapUvs`. The existing sampler-count test keeps pbr.frag at ≤ 16.

### 5. Wire the flagship room and the house, with Age and Use controls

**File**: `crates/simbiguity-render-wasm/src/flagship_scene/mod.rs`

`build_flagship_room_inner` computes traffic paths with `simbiguity_props::traffic::traffic_paths`. They run from the door opening placed in `crates/simbiguity-render-wasm/src/flagship_scene/layout.rs` to the chair, writing-box table and hearth, around the dressing keep-outs in `crates/simbiguity-render-wasm/src/flagship_scene/dressing.rs`. The window is that layout's window `Opening`. It then calls `bake_scene_wear` with default `LivedIn { age_years: 40.0, use_level: 0.5, environment: DryRoom }`. `FlagshipRoom::set_lived_in(age, use)` calls `restyle_scene_wear`. **File**: `crates/simbiguity-render-wasm/src/flagship.rs` exports `render_flagship_set_lived_in(h, age_years: f64, use_level: f64) -> u32` and new exports `render_flagship_mesh_wear_ptr` and `render_flagship_mesh_wear_len`, plus regenerated headers (`cargo run -p xtask -- headers`). `site/demos/flagship-room/controls.js` `bindFlagshipControls` adds Age (0–100 y) and Use (0–1) sliders, and their values go into the URL state in `site/demos/flagship-room/state.js`. **File**: `crates/simbiguity-house-wasm/src/furnishing.rs`: `furnish_room` turns the `build_corridor_keep_out` boxes' centre lines into traffic paths, and the house build calls the same bake once for all rooms.

### 6. Guards: realism board and frame budget

**File**: `xtask/src/realism_tests.rs`

`flagship_room_flip_vs_reference` and `house_side_by_side_and_broken_room_fail_floor` run with the default lived-in state on, with the reference carrying the same wear. Add `flagship_lived_in_reads_as_lived_in`, which renders both reference and live at default wear and asserts measurable, correctly placed wear: corner/corridor dust ratio and window/far-wall fade ratio, sampled at known floor and curtain points. Speed: `wear_restyle_cost_ratio` in `crates/simbiguity-render/src/wear.rs` uses `simbiguity_core::timing::measure_interleaved_ratio` + `check_ratio_budget`, with its entry added to `crates/simbiguity-render/timing-inventory.toml`. `flagship_wear_bake_cost` is `#[ignore = "realtime_budget"]`. The browser bench (`scripts/browser-bench/scorecard.js`) records house and flagship idle p95 with `?wear=0` vs default in the same session.

## Reused existing code

- `dust`, `edge_wear`, `fingerprints`, `scuffs_along`, `apply_weathering`, `Environment` (ISO 9223 rates, Nazaroff dust flux, humidity) from `crates/simbiguity-texture/src/weathering.rs`
- `Noise` from `crates/simbiguity-texture/src/noise.rs`; `metal::OXIDE`, `metal::BRASS` from `crates/simbiguity-texture/src/metal.rs`
- `TriMesh::vertex_curvature` from `crates/simbiguity-geometry/src/measure.rs`; `Opening`/`Wall` from `crates/simbiguity-geometry/src/room.rs`
- `TraceScene` and its BVH ray queries from `crates/simbiguity-render/src/trace/scene.rs` (AO and daylight rays); the unique-mesh-per-static-node loop in `prepare_scene_for_bake` (`crates/simbiguity-render/src/bake/baker.rs`); the per-mesh side-stream pattern of `mesh_lightmap_uvs` / `set_mesh_lightmap_uvs` in `crates/simbiguity-render/src/scene.rs`
- `dress_room`, `RoomDressingSpec::keep_out` from `crates/simbiguity-props/src/dress.rs`; `room_shell` from `crates/simbiguity-props/src/room/shell.rs`; `Imperfection::wear_seed` from `crates/simbiguity-props/src/lib.rs` (per-prop noise phase)
- `build_corridor_keep_out` / `furnish_room` from `crates/simbiguity-house-wasm/src/furnishing.rs`
- the `lightmapUvs` upload path in `site/js/gl-ops.js` and `site/js/flagship-bridge-io.js`
- `measure_interleaved_ratio` / `check_ratio_budget` from `simbiguity-core` timing; FLIP floors in `site/realism-floor.txt`
- reference values and patterns from the completed plans `surfaces-that-show-their-age-...` (masks, cited rates) and `water-that-soaks-in-...` (cited porous-material data style); the per-hero bakes in `crates/simbiguity-render-wasm/src/aging_scene.rs` stay as the close-up demo

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `light_dose_ten_years_two_percent_daylight_factor` | 6.0 | 1e-9 | required | Mlux·h: 0.02 × 10 000 lx × 3000 h/yr × 10 yr |
| `sun_fade_zero_without_light` | 0 | 0 | required | dose 0 gives exactly no fade for every Blue Wool class |
| `sun_fade_dose_to_noticeable_doubles_per_blue_wool_step` | 2.0 | ±1% | required | ratio of JNF dose BW(n+1)/BW(n) |
| `open_plane_daylight_factor_is_one` | 1.0 | ±2% | required | upward point, no walls: every cosine ray reaches sky |
| `point_facing_blank_wall_daylight_factor_is_zero` | 0 | 0 | required | room with no openings |
| `traffic_path_straight_across_empty_floor` | 4.0 | ±0.05 m | required | door to chair 4 m apart, no obstacles |
| `traffic_path_goes_around_table` | ≥ 4.6 | — | required | 1 m table centred on the straight line forces a detour |
| `lived_in_new_is_identity` | 0 | 0 | required | age 0 gives all wear bytes zero for every vertex |
| `dust_zero_on_downward_vertices` | 0 | 0 | required | underside of the table top in the flagship room |
| `vertex_wear_deterministic_for_seed` | 0 | 0 | required | byte-identical streams across two builds |
| `room_shell_without_wear_cells_unchanged` | 0 | 0 | required | mesh hash equal to today's room_shell |
| `corner_dust_exceeds_corridor_dust` | ≥ 3.0 | — | target | floor-corner / door-path dust ratio at default wear |
| `curtain_fade_near_window_exceeds_far_side` | ≥ 2.0 | — | target | window-facing vs wall-facing curtain fade |
| `flagship_room_flip_vs_reference` | ≤ 0.09 | — | target | existing floor, now with wear on both sides |
| `flagship_room_detail_energy_with_wear` | ≤ 0.04 | — | target | existing detail_energy floor holds |
| `house_flip_with_wear` | ≤ 0.15 | — | target | existing house floor holds |
| `wear_stream_not_resent_per_frame` | 0 | 0 | target | wear bytes in frame 2..60 command/upload traffic after load |
| `wear_restyle_cost_ratio` | ≤ 1.25 | — | target | median ratio vs reference loop, ×baseline recorded at landing |
| `flagship_wear_bake_cost` | ≤ 60 | — | advisory | ms, native release, realtime_budget group |
| `flagship_wear_stream_bytes` | ≤ 1.0 | — | advisory | MB (4 B × vertices) |
| `house_idle_p95_wear_on_vs_off` | ≤ 1.03 | — | target | browser bench ratio, same session, reference Mac |

## Scenarios to Demonstrate

- Flagship room at Noon, Age 0 / Use 0: spotless, matching today's look exactly
- Flagship room at Golden Hour, Age 40 / Use 0.5 (default): dusty mantel top and picture-frame tops, clean frame sides, a dull scuffed lane from the door to the armchair and hearth, pale worn chair arms, a faded window-side curtain
- Flagship room Age 100 / Use 0.1 ("shut up for a century"): heavy even dust including on the floor, almost no scuffing
- Flagship room Age 100 / Use 1.0 ("busy family home"): little dust on the walking lanes, deep scuffs, polished brass handles with fingerprints, tarnish left only in brass crevices
- House demo: every furnished room shows door-to-door traffic lanes from its corridors and dust in the corners, with no per-room hand work