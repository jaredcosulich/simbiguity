---
title: "perf -- One walkable world: step out of a furnished cottage onto the landscape under one live sun, with exterior portals and streamed load"
mode: ui
createdAt: "2026-12-21T21:10:21Z"
prefix: "perf"
order: 26
source: manual
---

## Summary

Today the house, the landscape, the sky and the sea are separate demos. You can walk ten rooms in `house`, or walk the hills in `landscape`, but you can never step out of a door. This plan builds the first piece of one continuous world: a new **"One walkable world"** demo.

You start inside a small furnished cottage built from the prop kit. Through the open front door you can see the 4 km clipmap landscape lit by the same sun as the room. You walk through the doorway onto the hillside and keep walking.

- **One sun.** Moving the hour slider changes the light both inside and outside: sunlight through the windows and the outdoor shadows move together.
- **Your eye adapts.** Stepping from the dim room into noon daylight briefly over-exposes, then settles, the way a real eye does.
- **Only what you can see is drawn.** Inside with the door shut, no terrain, sky or rocks are drawn. Outside, the cottage's furniture is drawn only when you can see it through a doorway or window.
- **Fast first picture.** The page shows the cottage and the nearby ground first, then streams in the rocks, the far terrain detail and the scanned textures without stalling your walk.

This is a showcase that joins existing building blocks. It is not a game engine and it does not couple engines to each other.

Measured on 2026-12-21 (reference Mac, Chrome):

| Demo | Ready | Download | Renderer |
|---|---|---|---|
| `house` | 3 801 ms | 4.23 MB | WebGPU |
| `landscape` | 2 520 ms | 2.67 MB | WebGL2 only |
| `walk` | 309 ms | 0.73 MB | — |

All three hold 59.9 fps when idle. The joined world must be ready to walk sooner than either `house` or `landscape` alone, and hold 60 fps while you walk through the doorway.

## Key Decisions

- **A showcase, not engine coupling.** The project's rule is "combining engines happens in your program" (`ARCHITECTURE.md`, and the memory note "keep engines modular"). So all joining happens in one bridge module, which passes plain numbers between pieces:
  - sun direction and illuminance from `simbiguity-sky`;
  - colliders from `simbiguity-physics`;
  - a heightfield from `simbiguity-render`.

  No engine or presentation crate learns about another. The only library change is a general renderer feature: exterior portals in `portals.rs`, useful to any building on any terrain.
- **It lives in `simbiguity-render-wasm`, not a new bridge (milestone 1).** Everything it reuses is already in that bridge:
  - landscape scene, rocks, colliders and fields: `landscape_scene.rs`, `landscape_rocks.rs`, `landscape_fields.rs`;
  - sun and sky lighting: `compute_sky_lighting`;
  - `simbiguity-props` (room kit) and `simbiguity-physics` (`CharacterController`) are already dependencies.

  "Nothing depends on a bridge", so a new `simbiguity-world-wasm` could not reuse these without first moving them. The cost is bridge size. `simbiguity_render_wasm.wasm` is 909 659 B against its 923 757 B budget line (`site/pkg-baseline.txt`). Growth is capped at about 40 KB, with a budget reason line.
- **A cottage from the prop kit, not the ten-room house.** The house builder (`crates/simbiguity-house-wasm/src/house_scene.rs` and `furnishing/`) lives in a bridge, so it cannot be reused without a move. Milestone 1 uses instead:
  - `simbiguity_props::room::room_shell` with a door `Opening` and two window openings;
  - `room::door::door` and `room::window::window_assembly`;
  - `crates/simbiguity-props/src/dress.rs` for furniture and clutter.

  That makes a one- or two-room cottage. This matches the queued `perf--real-rooms-everywhere-the-box-room-demos-get-furnished-finished-rooms-from-the-prop-kit` plan, which can supply its `RoomPreset` once it lands. It is not a prerequisite.
- **Exterior portals are the core technique.** `Level::visibility` currently treats an eye outside every cell as "frustum only", which draws every interior node. Milestone 1 adds a portal whose far side is the outdoors:
  - **Inside**, the outdoors (terrain, grass, rock instances, sky) is drawn only if an exterior portal is reached.
  - **Outside**, room contents are drawn only through exterior portals. The exterior shell nodes are always drawn.

  A closed door shuts both ways.
- **One sun and one exposure.** One `SkyLighting` from `compute_sky_lighting(hour, turbidity)` feeds `Scene::set_daylight` for the whole scene. That one light lights the hillside and falls through the windows. The cottage's ceiling lamp is reached through `Level::light_reach`. A single `AutoExposure` (`crates/simbiguity-render/src/eye.rs`) adapts across the threshold. Indoor and outdoor never get separate exposures.
- **The cottage sits on a flattened pad.** A `SitePad` heightfield wraps `ProceduralTerrain`. It is flat under the footprint, plus a 2 m apron, and blends smoothly into the hills over 6 m. Clipmap, colliders and fields all sample the same function, so the floor and the ground never disagree.
- **Streaming is staged in Rust, paced from JS.** The first frame needs only:
  - the cottage;
  - the `Clipmap` centre and first rings;
  - the sky.

  Then `render_world_stream_step(h, budget_ms)` advances one stage per call: rock scatter in 1 000-instance slices, `LandscapeSimFields` hydrology, local colliders, then scanned rocks. The JS loop gives each call at most 4 ms of a frame. Texture scans keep using `site/js/terrain-atlas-stream.js` and `site/js/texture-assets.js`.
- **Streaming must not change the final picture (realism guard on the speed work).** When streaming finishes, the world's frame fingerprint must be bit-identical to an eager build with the same seed.
- **Realism must not cost frames (speed guard on the realism work).** Two limits apply while walking through the doorway:
  - p95 frame time ≤ 16.7 ms;
  - no single frame over 33.4 ms (no hitch).

  This holds in the native realtime test and in the browser walk runner.
- **Renderer.** Use `pickExecutor` (`site/js/engines/bridge.js`), so the world gets WebGPU where available, like `house` (`site/js/shaders/wgsl/terrain_vert.wgsl` exists). If a terrain pass is missing on WebGPU, fall back to `WebGL2Executor` as `landscape` does. Say so in the readout rather than hiding it.
- **Out of scope for milestone 1**, each a named follow-up:
  - **M2, shore and sea.** A shoreline with `Scene::ocean`, matching the `sea` demo's spectrum.
  - **M3, weather.** `simbiguity-weather` cloud cover dims the one sun. Rain wets the outdoor stone and the window glass together through `surface-weather`.
  - **M4, the ten-room house in the world.** Move `house_scene.rs` and `furnishing/` out of `simbiguity-house-wasm` into a library (or rebuild them from `RoomPreset`).
  - **M5, a separate bridge.** Split into `simbiguity-world-wasm` if `render_wasm` growth exceeds its budget. That needs sky→light code shared through a `simbiguity-sky-view` crate (layer 5).
  - **Ray-traced GI** in the world. It waits for the queued `perf--indirect-light-at-60-fps-adopt-the-flagship-gi-fixes-and-governor-without-losing-the-red-wall-colour-bleed` plan; milestone 1 uses probes and baked IBL only.

## Implementation

### 1. Exterior portals: the outdoors as a cell

**File**: `crates/simbiguity-render/src/portals.rs`

Add `Level::add_exterior_portal(cell, polygon) -> usize` and `Level::place_outside(node)`. Extend `Visibility` with:

- `outside: bool`: the outdoors was reached;
- `outside_frustums: Vec<Frustum>`: the narrowed frustums the outdoors was seen through, for culling rock instances and grass.

In `Level::visibility`:

- **Eye inside a cell:** recursion that crosses an exterior portal sets `outside` and records the frustum clipped by `Frustum::through_polygon`.
- **Eye outside every cell:** instead of `Visibility::frustum_only`, draw the outside nodes by the view frustum. Then recurse into a cell only through exterior portals that the view frustum clips to a non-empty opening, reusing `recurse` and `DOORWAY_REACH`.

A closed door (`Portal::open == false`) blocks both directions. Tests use hand-computed cases on a 4 × 4 m room with a 0.9 m doorway:

- standing 3 m out, facing the door, sees the room;
- facing away sees no interior node;
- standing inside, facing the shut door, gives `outside == false`.

### 2. The world scene: cottage on a pad in the landscape, one sun

**New file**: `crates/simbiguity-render-wasm/src/world_scene.rs`

Build the composed `Scene`:

- **Ground.** A `SitePad` heightfield (`impl Heightfield`) wraps `ActiveHeightfield::Hills(ProceduralTerrain::default())` with the flat pad and smooth blend. Terrain, grass, atmosphere and rocks come from `build_landscape_scene_with_fields`, but without rocks inside the pad.
- **Cottage.** Built from `simbiguity_props::room::room_shell` (front door opening and two windows), `door` and `window_assembly`, then dressed with `simbiguity_props::dress`. Materials go through `MaterialCache`. The `Level` gets one exterior portal per opening.
- **Light.** One `SkyLighting` from `compute_sky_lighting(hour, turbidity)` feeds `Scene::set_daylight`, plus one ceiling `LightSource`.
- **Colliders.** Cottage colliders come from the props' `ConvexPart`s and wall meshes. Hand them to `build_local_colliders_with_rocks` next to the terrain patch.

### 3. The `render_world_*` bridge: walk, look, door, hour, encode

**New file**: `crates/simbiguity-render-wasm/src/world.rs`

`WorldView` holds:

- the scene;
- the `Level`;
- a `CharacterController` (settings as in `landscape.rs`, but 1.4 m/s walking pace, not 12 m/s);
- a `FirstPersonCamera`;
- an `AutoExposure`.

Exports follow the usual bridge rules: handles, `i32` status codes, linear-memory buffers, and only the C-mappable types listed in `repo-rules/src/bridge_headers.rs`.

| Export | What it does |
|---|---|
| `render_world_new(seed, hour)` | builds the world; returns a handle |
| `render_world_step(h, fwd, strafe, dt)` | fixed 1/60 s substeps; rebuilds local colliders when the player leaves the collider patch, as `landscape.rs` does with `collider_center` |
| `render_world_look` | turns the camera |
| `render_world_set_hour` | moves the sun |
| `render_world_set_door(h, open)` | opens or shuts the front door |
| `render_world_encode` | culls and encodes the frame (below) |
| `render_world_readouts` | the readouts below |
| `render_world_commands_ptr` | address of the encoded frame |

`render_world_encode` runs `Level::visibility`. It sets `Terrain::visible`, grass and instance-set visibility from `Visibility::outside`, and culls rock instances against `outside_frustums`. Then it calls `encode_frame`.

Readouts:

- inside or outside;
- cells drawn;
- whether the outside was seen;
- nodes drawn;
- clipmap vertices;
- `ev100` and adaptation luminance;
- stream stage and percentage done;
- per-stage build milliseconds.

Register in `crates/simbiguity-render-wasm/src/lib.rs` and add the world to `determinism.rs` (`render_det_probe` scenario). Regenerate headers and exports with `cargo run -p xtask -- headers` and `cargo run -p xtask -- exports`. Add a `#[ignore = "realtime_budget"]` frame test `world_frame_p99` to `crates/simbiguity-render-wasm/timing-inventory.toml`.

### 4. Staged streaming load

**New file**: `crates/simbiguity-render-wasm/src/world_stream.rs`

A `WorldStream` state machine:

1. `Core`: cottage, pad, clipmap centre and inner rings, sky. Done inside `render_world_new`.
2. `Rings`: the remaining clipmap levels.
3. `Rocks(n)`: `scatter_rocks_species` in 1 000-instance slices.
4. `Fields`: `LandscapeSimFields::build`.
5. `Colliders`.
6. `Done`.

`render_world_stream_step(h, budget_ms)` runs stages until the budget is spent and returns the stage. Each stage is deterministic and independent of the slice size, so the end state equals the eager build: the stream's output is consumed in a fixed order. Time is read only to decide *when to yield*, never to decide *what to build*. Record each stage's cost for the readouts.

### 5. The demo page

**New file**: `site/demos/world/demo.js`

Add with it:

- `site/demos/world/index.html`;
- `site/demos/world/demo.toml`: crates `simbiguity-render-wasm`, `simbiguity-props`, `simbiguity-physics`, `simbiguity-sky`, `simbiguity-render`;
- `site/demos/world/state.js` and `controls.js` with node tests;
- the thin wrapper `site/js/world-bridge.js` with `site/js/world-bridge.test.js`, in the style of `site/js/landscape-bridge.js`.

The loop:

- WASD and drag-look reuse `site/demos/landscape/input.js` (`bindWalkKeys`, `bindDragLook`).
- Each rAF calls `step`, then `stream_step` with what is left of a 4 ms slice, then `encode` and replay.
- Hash places: `#inside`, `#doorway`, `#hillside`, `#look-back`. Also hour, door state and seed.
- The HUD shows the readouts from step 3.
- Texture scans load through `terrain-atlas-stream.js` and `fetchScannedModels` after the first frame.

No logic in JS beyond pacing and input.

### 6. Budgets, health sweep and walk runner

**File**: `site/pkg-budget/simbiguity_render_wasm.txt`

Add a reason line for the world module, capped at about 40 KB growth. Register `world` with:

- the demo health sweep and the realism board, from the queued plans `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during` and `perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them`, when those land;
- a scripted walk: `#inside` → through the door → 30 m up the hill → turn and look back.

That walk is how the browser measures the threshold-crossing hitch and walking p95.

## Reused existing code

- `crates/simbiguity-render/src/portals.rs`: `Level`, `Visibility`, `Frustum::through_polygon`, `DOORWAY_REACH` and `light_reach`. Extended, not replaced.
- `crates/simbiguity-render/src/clipmap.rs`: `Clipmap`, `Terrain` (which has a `visible` flag), the `Heightfield` trait and `ProceduralTerrain`.
- `crates/simbiguity-render-wasm/src/landscape_scene.rs`: `build_landscape_scene_with_fields`, `compute_sky_lighting`, `SkyLighting` and `ActiveHeightfield`.
- `crates/simbiguity-render-wasm/src/landscape_rocks.rs`: `scatter_rocks_species` and `build_local_colliders_with_rocks`.
- `crates/simbiguity-render-wasm/src/landscape_fields.rs`: `LandscapeSimFields`.
- `crates/simbiguity-render-wasm/src/landscape.rs`: the pattern for driving a `CharacterController` with re-centred colliders and a `FirstPersonCamera`.
- `crates/simbiguity-props/src/room/shell.rs`, `crates/simbiguity-props/src/room/door.rs` and `crates/simbiguity-props/src/room/window.rs`, plus `crates/simbiguity-props/src/dress.rs`, for the cottage.
- `crates/simbiguity-render/src/eye.rs`: `AutoExposure`.
- `crates/simbiguity-physics/src/character.rs`: `CharacterController`.
- `site/js/terrain-atlas-stream.js`, `site/js/texture-assets.js` and `site/js/scanned-models.js` for texture streaming.
- `site/demos/landscape/input.js` for walk and look input.
- `site/js/engines/bridge.js` (`pickExecutor`).
- Completed plans this builds on:
  - `render-a-whole-house-first-person-camera-frustum-and-portal-culling-level-of-detail`
  - `outdoor-worlds-to-the-horizon-clipmap-terrain-instanced-forests-with-impostors-and-aerial-perspective`
  - `walkable-worlds-triangle-mesh-colliders-and-a-first-person-character-controller`
  - `sun-and-sky-from-date-time-and-place-solar-position-daylight-and-sky-colour`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `exterior_portal_inside_facing_open_door_sees_outside` | 1 | 0 | required | `Visibility::outside` true; one outside frustum, clipped to the 0.9 m doorway |
| `exterior_portal_inside_door_shut_hides_outside` | 0 | 0 | required | `outside` false; terrain not encoded |
| `exterior_portal_outside_facing_away_draws_no_interior_node` | 0 | 0 | required | interior node count; shell nodes still drawn |
| `exterior_portal_outside_through_door_draws_room` | ≥ 1 | 0 | required | room cell reached via the exterior portal from 3 m out |
| `site_pad_is_flat_under_cottage_footprint` | ≤ 0.001 | 0 | required | max height deviation (m) across footprint + 2 m apron |
| `site_pad_blend_slope_is_walkable` | ≤ 30 | 0 | required | max blend slope (degrees), under the controller's max climb angle |
| `one_sun_lights_indoors_and_outdoors` | 1 | 0 | required | exactly one `LightSource::Sun`, equal to `compute_sky_lighting(hour)` bit for bit |
| `walk_through_front_door_reaches_hillside` | ≤ 0.05 | 0 | required | foot height minus `SitePad` height (m) 10 m beyond the door |
| `streamed_world_matches_eager_build_fingerprint` | 0 | 0 | required | fingerprint mismatch count; budgets 1, 4 and ∞ ms all give one final state |
| `world_det_replay_bit_identical` | 0 | 0 | required | determinism probe mismatch |
| `exposure_adapts_stepping_outside_at_noon` | ≥ 4 | 0 | target | settled `ev100` outside minus inside, EV |
| `world_first_frame_ready_ms` | ≤ 1500 | — | target | browser; was 2 520 (landscape) and 3 801 (house) |
| `world_stream_complete_ms` | ≤ 6000 | — | advisory | browser; all stages done, scans loaded |
| `world_stream_slice_ms_max` | ≤ 4 | 1 | target | longest single stream slice on the main thread |
| `world_frame_p99` | ≤ 16.7 | — | target | native CPU step + encode at 1440p; `realtime_budget`, ignored by default |
| `world_walk_p95_ms` | ≤ 16.7 | — | target | browser walk runner, scripted door walk |
| `world_threshold_crossing_max_frame_ms` | ≤ 33.4 | — | target | no hitch while crossing the doorway |
| `world_render_wasm_growth_bytes` | ≤ 40000 | — | advisory | `simbiguity_render_wasm.wasm` growth |
| `world_hillside_vs_landscape_flip` | ≤ 0.05 | — | advisory | same pose and hour as `landscape`, so joining does not degrade the outdoor picture |

## Scenarios to Demonstrate

- **Inside, noon, door open (`#inside`).** A furnished cottage room, correctly exposed. The doorway frames a bright, sunlit hillside, and a sun patch from the window lies on the floor. The HUD shows "outside seen: yes".
- **Inside, door shut.** The same view with the door closed. The HUD shows "outside seen: no" and clipmap vertices drawn at 0.
- **On the threshold (`#doorway`).** Mid-step, the view is briefly over-exposed outdoors. The `ev100` readout climbs as the eye adapts.
- **Hillside looking back at dusk (`#look-back`, hour 18.5).** The cottage on its pad in the hills, its lamp glowing through the windows. Only the room seen through the windows is drawn (cells drawn: 1). The distance has aerial haze.
- **Streaming in progress.** A first frame shows the cottage and the nearby ground while rocks and far rings fill in. The HUD stream readout counts up to 100 % without a dropped frame.