# The simbiguity browser API

simbiguity's engines are Rust crates. To run in a web page, each engine is
compiled to WebAssembly through a small **bridge** crate
(`crates/simbiguity-<engine>-wasm`) and paired with a small, hand-written
**ES module** (`site/js/engines/<engine>.js`). This document describes that
pair as a public API: what the files are, the rules every bridge follows, and
the full list of exports. It is written for someone building their own page
or game on top of simbiguity, who should not need to read any Rust.

There is no npm package, no bundler and no generated glue. You copy files
into your project (or load them from a URL) and import them.

**Native (C) libraries:** the same bridge crates also build as native
`cdylib`/`staticlib` libraries with generated C headers for Godot, Unity,
Unreal, and C/C++ hosts — see [native-api.md](native-api.md).

## A worked example: drop a box on a floor

```html
<canvas id="view" width="800" height="600"></canvas>
<script type="module">
  import { loadPhysics } from "./js/engines/physics.js";
  import { WebGL2Executor } from "./js/webgl2-executor.js";

  const physics = await loadPhysics("./pkg/simbiguity_physics_wasm.wasm");
  const world = physics.World.create("box_drop");

  const canvas = document.getElementById("view");
  const gpu = await WebGL2Executor.create(canvas.getContext("webgl2"));

  const DT = 1 / 60; // one fixed step per frame, in seconds
  function frame() {
    world.step(DT);
    const words = world.encode(canvas.width, canvas.height);
    for (let i = 0; i < world.meshCount; i++) {
      if (!gpu.hasMesh(i)) {
        gpu.uploadMesh(i, world.meshVertices(i), world.meshIndices(i), world.meshSurface(i));
      }
    }
    for (let i = 0; i < world.textureCount; i++) {
      if (!gpu.hasTexture(i)) {
        const tex = world.texture(i);
        gpu.uploadTexture(tex.id, tex.width, tex.height, tex.pixels, tex.srgb);
      }
    }
    gpu.execute(words);
    requestAnimationFrame(frame);
  }
  frame();
</script>
```

What happens, line by line:

1. `loadPhysics` fetches the `.wasm`, asks it which API version it speaks,
   checks every export the module needs is present, and returns an object
   API. If the file and module come from different releases it throws a
   `BridgeVersionError` with a message saying so, before anything runs.
2. `World.create("box_drop")` builds a world inside WebAssembly and keeps
   only a **handle** (a number) in JavaScript.
3. Each frame advances the world by one fixed step, then asks Rust to
   **encode** the frame as a draw-command buffer, a flat array of 32-bit
   words. The WebGL2 executor replays those words on the GPU. JavaScript never
   decides what to draw; it only uploads meshes and replays commands.

The page at `site/examples/box-drop/` is this example, runnable, with a
second engine and the material catalog loaded beside it.

## Files

| File | What it is |
|---|---|
| `pkg/simbiguity_<engine>_wasm.wasm` | the compiled bridge; imports nothing |
| `js/engines/bridge.js` | the shared loader, version check and helpers |
| `js/engines/<engine>.js` | the engine's module: its export list and object API |
| `js/<scene>-bridge.js`, `js/simbiguity*.js` | object wrappers the engine modules re-use |
| `js/webgl2-executor.js` and `js/shaders/` | replays draw-command buffers with WebGL2 |

Keep the `js/` folder's layout as it is: modules import each other, and the
executor fetches its shaders, by relative path.

## Naming

Every export is named **`<engine>_<rest>`**, all lowercase, words joined by
underscores. The engine name comes first so that several bridges on one page
can never be confused, and so you can tell from any call which `.wasm` it
belongs to. Where one bridge hosts several kinds of object, the object's name
comes next: the render bridge's sun scene is `render_sun_new`,
`render_sun_encode` and so on; the circuits view bridge's puzzle board is
`circuits_view_puzzle_place`.

| Engine | Bridge file | Module |
|---|---|---|
| physics | `simbiguity_physics_wasm.wasm` | `engines/physics.js` |
| render | `simbiguity_render_wasm.wasm` | `engines/render.js` |
| materials (cited catalog of real materials, finishes and pair friction) | `simbiguity_materials_wasm.wasm` | `engines/materials.js` |
| circuits | `simbiguity_circuits_wasm.wasm` | `engines/circuits.js` |
| circuits view (3D circuits, puzzles, sandbox) | `simbiguity_circuits_view_wasm.wasm` | `engines/circuits-view.js` |
| thermal | `simbiguity_thermal_wasm.wasm` | `engines/thermal.js` |
| waves | `simbiguity_waves_wasm.wasm` | `engines/waves.js` |
| audio | `simbiguity_audio_wasm.wasm` | `engines/audio.js` |
| house | `simbiguity_house_wasm.wasm` | `engines/house.js` |
| walk (walkable room, character controller) | `simbiguity_walk_wasm.wasm` | `engines/walk.js` |
| fluids (smoke rooms, stir tank, liquid pools) | `simbiguity_fluids_wasm.wasm` | `engines/fluids.js` |
| chemistry (reaction rates: letter, painting, radium dial; flames: candle, door draught, oil lamp) | `simbiguity_chemistry_wasm.wasm` | `engines/chemistry.js` |
| colour (spectra, historical pigments, paint mixing, metamerism) | `simbiguity_colour_wasm.wasm` | `engines/colour.js` |
| snow (snowfall accumulation, compaction, energy-balance melt, Stefan lake ice) | `simbiguity_snow_wasm.wasm` | `engines/snow.js` |
| life (Lotka–Volterra predator–prey cycles, 3-species garden food chain, Daisyworld climate regulation, spatial reaction–diffusion landscapes, Mendelian Punnett crosses & chi-squared) | `simbiguity_life_wasm.wasm` | `engines/life.js` |
| wind (3D mass-consistent wind field, log-law boundary layer, ridge speed-up, Kaimal frozen turbulence) | `simbiguity_wind_wasm.wasm` | `engines/wind.js` |

## Versions

Each bridge exports `<engine>_abi_version()`, returning a whole number. Each
bridge's current version is listed in the reference tables below (bridges are at
**1** unless noted otherwise) and in every release's
`browser-api-versions.json`. It goes up by one whenever an export is renamed,
removed or changes meaning; adding a new export does not change it. The build
enforces this rule: removing or changing a recorded export signature without
raising `ABI_VERSION` fails the build. Each engine module states the version it
speaks as `ABI_VERSION` and refuses to load any other, with a message like:

> simbiguity_physics_wasm.wasm speaks physics browser API version 2, but this
> physics.js speaks version 1. Download both files from the same release.

A `.wasm` with no version export at all (one built before versions existed)
is refused the same way. Always take a `.wasm` and its module from the same
release.

## Handles

Things that live inside a bridge (a world, a circuit, a scene) are created by
a `<engine>_…_new` style export, which returns a **handle**: a positive
32-bit number. **A handle of `0` means creation failed**; read the last error
for why. Pass the handle as the first argument of every call about that
object, and release it with the matching `…_free` export when you are done.
Freed handles are never reused, so a stale handle fails cleanly instead of
reaching a newer object.

## Status codes and errors

Exports that can fail return an `i32`: **zero or more is success** (often a
useful number such as a length), **negative is an error code**. After a
negative code (or a `0` handle), two exports locate a UTF-8 message in
memory: `<engine>_last_error_ptr()` and `<engine>_last_error_len()`. The
engine modules do this for you: `bridge.check(code)` returns non-negative
codes and throws a `BridgeError` carrying `engine`, `code` and the bridge's
own message otherwise.

Codes common to all bridges: `-1` is an unknown or freed handle. Other codes
are specific to each bridge and documented in its `status.rs`; the message
text is always the thing to show a person.

## Memory: who owns which bytes

A bridge's memory is one `ArrayBuffer` (`exports.memory.buffer`). Data flows
through it in two directions:

- **Out of the bridge** (positions, mesh vertices, draw commands, text): an
  export returns a pointer (`…_ptr`) and another gives the length (`…_len`,
  or the return value of the call that produced it, such as an encode). The
  **bridge owns these bytes**. Read them, or copy them, before your next call
  into the same bridge: the next call may overwrite or move them. Never free
  them.
- **Into the bridge** (a saved layout, a share code): ask for space with
  `<engine>_mem_alloc(len)`, write your bytes at the returned address, pass
  `(ptr, len)` to the export that reads them, then release the space with
  `<engine>_mem_free(ptr, len)`, giving the same `len`. **You own these
  bytes** from alloc to free. Only the bridges that take bytes in
  (circuits, circuits view, render) have these two exports.

Memory can grow during any call, which detaches typed-array views made
before it. Make views fresh after each call (the `Bridge` helpers `f32`,
`f64`, `u32`, `u8` and `string` do exactly that) rather than keeping one.

## Units

SI throughout, unless a name says otherwise: metres, kilograms, seconds,
newtons, joules, volts, amperes, ohms, watts, kelvin. Angles passed to camera
calls are in **degrees** (their parameters say so, for example `yaw_deg`).
Colours in pixel buffers are 8-bit RGBA. Readout arrays are documented next
to the class that decodes them.

## Time and determinism

Simulations advance by **fixed steps**. Pass the same `dt` each time (for
example 1/60 s once per animation frame), never a measured frame time. The
same handle, given the same calls with the same numbers, produces
bit-identical results on every machine. That is what puzzle checking, undo,
replay and simbiguity's own tests rely on. Anything random is seeded
explicitly through the API; no bridge reads the clock or a global random
source. Every bridge also exports `<engine>_fingerprint`,
`<engine>_det_probe`, and `<engine>_det_replay` for bit-exact native-vs-WASM
and snapshot-replay checks.

## Drawing

Bridges that show something do not draw. Their `…_encode(handle, width,
height)` export writes a draw-command buffer for a canvas of that size and
returns its length in 32-bit words; `…_commands_ptr(handle)` locates it.
`WebGL2Executor.execute(words)` replays it. Meshes referred to by the
commands are numbered from 0. Upload each once with `uploadMesh(id,
vertices, indices)` (`…_mesh_count`, `…_mesh_vertices_ptr/len`,
`…_mesh_indices_ptr/len`), and check `hasMesh` because an encode can add
new meshes. Several bridges can share one executor on one page, as long as
each keeps its own mesh ids apart (or uses its own executor and canvas).

## Combining engines on one page

Load each bridge with its own module. They are independent WebAssembly
instances with separate memories, so they cannot interfere with each other.
Engines exchange data through ordinary JavaScript numbers. For example, a
game reads a box's position from physics and passes it to a renderer scene.
Keep each engine on the same fixed `dt` so their clocks agree.

## Releases

Every version tag (`v*`) publishes a GitHub release with:

- each bridge's `.wasm`, as its own file;
- `browser-api-versions.json`: every bridge's engine name, `.wasm` filename and
  current `abiVersion` (also included inside the zip);
- `simbiguity-browser-<tag>.zip`: the `pkg/` and `js/` folders laid out as
  above (the engine modules, the wrappers they use, the executor and its
  shaders), ready to copy into a project.

## Export reference

Every export of every bridge, grouped by the object it acts on. This list,
each engine module's `EXPORTS` array and the Rust source are checked against
each other by `repo-rules/src/bridge_api_tests.rs`, so it is always complete.

### physics: `simbiguity_physics_wasm.wasm`, `engines/physics.js`

| Group | Exports |
|---|---|
| status | `physics_abi_version`, `physics_last_error_len`, `physics_last_error_ptr` |
| determinism | `physics_det_probe`, `physics_det_replay`, `physics_fingerprint` |
| world | `physics_advance`, `physics_commands_ptr`, `physics_encode`, `physics_free`, `physics_hanging_chain_readout`, `physics_impacts_len`, `physics_impacts_ptr`, `physics_mesh_count`, `physics_mesh_indices_len`, `physics_mesh_indices_ptr`, `physics_mesh_surface_len`, `physics_mesh_surface_ptr`, `physics_mesh_vertices_len`, `physics_mesh_vertices_ptr`, `physics_momentum`, `physics_new_ball_pit`, `physics_new_binary`, `physics_new_box_drop`, `physics_new_chain`, `physics_new_cloth`, `physics_new_cloth_scene`, `physics_new_cradle`, `physics_new_double_pendulum`, `physics_new_driven_oscillator`, `physics_new_figure_eight`, `physics_new_orbit`, `physics_new_pendulum`, `physics_new_projectile`, `physics_new_rolling_ramp`, `physics_new_sliding_block`, `physics_new_spring_mass`, `physics_new_tennis_racket`, `physics_particle_count`, `physics_positions_ptr`, `physics_push`, `physics_results_ptr`, `physics_set_camera`, `physics_set_cradle_speed`, `physics_set_driven_oscillator_c`, `physics_set_driven_oscillator_omega`, `physics_set_friction`, `physics_set_integrator`, `physics_set_pendulum_angle`, `physics_set_restitution`, `physics_set_time_scale`, `physics_set_wind`, `physics_step_time_ms`, `physics_tennis_racket_readout`, `physics_texture_count`, `physics_texture_height`, `physics_texture_pixels_len`, `physics_texture_pixels_ptr`, `physics_texture_srgb`, `physics_texture_width`, `physics_time` |
| smooth (frame-pacing demo) | `physics_smooth_commands_ptr`, `physics_smooth_encode`, `physics_smooth_frame`, `physics_smooth_free`, `physics_smooth_idle`, `physics_smooth_mesh_count`, `physics_smooth_mesh_indices_len`, `physics_smooth_mesh_indices_ptr`, `physics_smooth_mesh_vertices_len`, `physics_smooth_mesh_vertices_ptr`, `physics_smooth_new`, `physics_smooth_readout`, `physics_smooth_render_scale`, `physics_smooth_set`, `physics_smooth_set_lens`, `physics_smooth_set_render_scale`, `physics_smooth_set_resolution_bounds`, `physics_smooth_step_resolution` |
| mech (mechanisms demo: door, drawer, lever, lamp on joints) | `physics_mech_act`, `physics_mech_commands_ptr`, `physics_mech_encode`, `physics_mech_frame`, `physics_mech_free`, `physics_mech_idle`, `physics_mech_mesh_count`, `physics_mech_mesh_indices_len`, `physics_mech_mesh_indices_ptr`, `physics_mech_mesh_vertices_len`, `physics_mech_mesh_vertices_ptr`, `physics_mech_new`, `physics_mech_pause`, `physics_mech_preset`, `physics_mech_readout` |
| hands (hands demo: pick up, carry, tilt and push with human strength) | `physics_hands_commands_ptr`, `physics_hands_encode`, `physics_hands_frame`, `physics_hands_free`, `physics_hands_idle`, `physics_hands_mesh_count`, `physics_hands_mesh_indices_len`, `physics_hands_mesh_indices_ptr`, `physics_hands_mesh_vertices_len`, `physics_hands_mesh_vertices_ptr`, `physics_hands_new`, `physics_hands_pause`, `physics_hands_pointer_down`, `physics_hands_pointer_move`, `physics_hands_pointer_up`, `physics_hands_precision`, `physics_hands_preset`, `physics_hands_push`, `physics_hands_readout`, `physics_hands_tilt` |
| softbody (soft bodies demo: neo-Hookean XPBD squash, cushion, plastic wire, shelf) | `physics_softbody_commands_ptr`, `physics_softbody_encode`, `physics_softbody_frame`, `physics_softbody_free`, `physics_softbody_hash_hi`, `physics_softbody_hash_lo`, `physics_softbody_idle`, `physics_softbody_mesh_count`, `physics_softbody_mesh_indices_len`, `physics_softbody_mesh_indices_ptr`, `physics_softbody_mesh_vertices_len`, `physics_softbody_mesh_vertices_ptr`, `physics_softbody_new`, `physics_softbody_orbit`, `physics_softbody_pause`, `physics_softbody_preset`, `physics_softbody_press`, `physics_softbody_readout`, `physics_softbody_zoom` |
| breakage (brittle fracture demo: Hertzian impact stress, Griffith–Irwin strength, 3D Voronoi shards) | `physics_breakage_commands_ptr`, `physics_breakage_drop`, `physics_breakage_encode`, `physics_breakage_frame`, `physics_breakage_free`, `physics_breakage_hash_hi`, `physics_breakage_hash_lo`, `physics_breakage_idle`, `physics_breakage_mesh_count`, `physics_breakage_mesh_indices_len`, `physics_breakage_mesh_indices_ptr`, `physics_breakage_mesh_vertices_len`, `physics_breakage_mesh_vertices_ptr`, `physics_breakage_new`, `physics_breakage_new_with`, `physics_breakage_orbit`, `physics_breakage_pause`, `physics_breakage_preset`, `physics_breakage_readout`, `physics_breakage_seek`, `physics_breakage_set_floor`, `physics_breakage_set_height`, `physics_breakage_set_seed`, `physics_breakage_zoom` |
| granular (granular materials demo: XPBD sand, gravel, soil, Beverloo hourglass, damp cohesion, deformable beach footprints) | `physics_granular_commands_ptr`, `physics_granular_encode`, `physics_granular_frame`, `physics_granular_free`, `physics_granular_hash_hi`, `physics_granular_hash_lo`, `physics_granular_idle`, `physics_granular_mesh_count`, `physics_granular_mesh_indices_len`, `physics_granular_mesh_indices_ptr`, `physics_granular_mesh_vertices_len`, `physics_granular_mesh_vertices_ptr`, `physics_granular_new`, `physics_granular_orbit`, `physics_granular_pause`, `physics_granular_preset`, `physics_granular_readout`, `physics_granular_reset`, `physics_granular_seek`, `physics_granular_set_material`, `physics_granular_set_moisture`, `physics_granular_walk`, `physics_granular_zoom` |

### render: `simbiguity_render_wasm.wasm`, `engines/render.js`

| Group | Exports |
|---|---|
| status | `render_abi_version`, `render_last_error_len`, `render_last_error_ptr` |
| determinism | `render_det_probe`, `render_det_replay`, `render_fingerprint` |
| memory | `render_mem_alloc`, `render_mem_free` |
| air | `render_air_advance`, `render_air_commands_ptr`, `render_air_encode`, `render_air_free`, `render_air_mesh_count`, `render_air_mesh_indices_len`, `render_air_mesh_indices_ptr`, `render_air_mesh_vertices_len`, `render_air_mesh_vertices_ptr`, `render_air_new`, `render_air_orbit`, `render_air_readouts`, `render_air_readouts_ptr`, `render_air_zoom` |
| camera | `render_camera_commands_ptr`, `render_camera_encode`, `render_camera_focus_m`, `render_camera_free`, `render_camera_mesh_count`, `render_camera_mesh_indices_len`, `render_camera_mesh_indices_ptr`, `render_camera_mesh_vertices_len`, `render_camera_mesh_vertices_ptr`, `render_camera_metered`, `render_camera_new`, `render_camera_orbit`, `render_camera_readouts`, `render_camera_readouts_ptr`, `render_camera_set_blades`, `render_camera_set_lens`, `render_camera_set_mode`, `render_camera_step`, `render_camera_zoom` |
| flagship | `render_flagship_acoustic_layout_len`, `render_flagship_acoustic_layout_ptr`, `render_flagship_bake_probes`, `render_flagship_caustic_map_cpu`, `render_flagship_caustic_map_cpu_ptr`, `render_flagship_commands_ptr`, `render_flagship_encode`, `render_flagship_free`, `render_flagship_invalidate_segments`, `render_flagship_load_model`, `render_flagship_look`, `render_flagship_mesh_count`, `render_flagship_mesh_indices_len`, `render_flagship_mesh_indices_ptr`, `render_flagship_mesh_surface_len`, `render_flagship_mesh_surface_ptr`, `render_flagship_mesh_vertices_len`, `render_flagship_mesh_vertices_ptr`, `render_flagship_mesh_wear_len`, `render_flagship_mesh_wear_ptr`, `render_flagship_new`, `render_flagship_new_baked`, `render_flagship_readouts`, `render_flagship_readouts_ptr`, `render_flagship_report_frame_ms`, `render_flagship_reset`, `render_flagship_set_air`, `render_flagship_set_gpu_driven`, `render_flagship_set_lived_in`, `render_flagship_set_mode`, `render_flagship_set_pose`, `render_flagship_set_preset`, `render_flagship_set_render_scale`, `render_flagship_set_seed`, `render_flagship_set_surface_detail`, `render_flagship_set_texture_budget`, `render_flagship_set_tier`, `render_flagship_step`, `render_flagship_step_exposure`, `render_flagship_texture_bindings_len`, `render_flagship_texture_bindings_ptr`, `render_flagship_texture_count`, `render_flagship_texture_height`, `render_flagship_texture_needs_len`, `render_flagship_texture_needs_ptr`, `render_flagship_texture_pixels_len`, `render_flagship_texture_pixels_ptr`, `render_flagship_texture_srgb`, `render_flagship_texture_width` |
| gallery | `render_gallery_commands_ptr`, `render_gallery_encode`, `render_gallery_free`, `render_gallery_mesh_count`, `render_gallery_mesh_indices_len`, `render_gallery_mesh_indices_ptr`, `render_gallery_mesh_surface_len`, `render_gallery_mesh_surface_ptr`, `render_gallery_mesh_vertices_len`, `render_gallery_mesh_vertices_ptr`, `render_gallery_new`, `render_gallery_new_weathered`, `render_gallery_orbit`, `render_gallery_readouts`, `render_gallery_readouts_ptr`, `render_gallery_set_time`, `render_gallery_texture_count`, `render_gallery_texture_height`, `render_gallery_texture_pixels_len`, `render_gallery_texture_pixels_ptr`, `render_gallery_texture_srgb`, `render_gallery_texture_width`, `render_gallery_zoom` |
| indirect | `render_indirect_advance`, `render_indirect_commands_ptr`, `render_indirect_encode`, `render_indirect_free`, `render_indirect_mesh_count`, `render_indirect_mesh_indices_len`, `render_indirect_mesh_indices_ptr`, `render_indirect_mesh_vertices_len`, `render_indirect_mesh_vertices_ptr`, `render_indirect_new`, `render_indirect_orbit`, `render_indirect_photo_still`, `render_indirect_readouts`, `render_indirect_readouts_ptr`, `render_indirect_report_frame_ms`, `render_indirect_set_flags`, `render_indirect_set_lamp_x`, `render_indirect_set_light`, `render_indirect_set_render_scale`, `render_indirect_set_rt_gi_active`, `render_indirect_trace_camera`, `render_indirect_trace_camera_ptr`, `render_indirect_trace_scene_pack`, `render_indirect_trace_scene_pack_len`, `render_indirect_trace_scene_pack_ptr`, `render_indirect_trace_scene_refit`, `render_indirect_zoom` |
| landscape | `render_landscape_commands_ptr`, `render_landscape_encode`, `render_landscape_free`, `render_landscape_load_rock`, `render_landscape_look`, `render_landscape_mesh_count`, `render_landscape_mesh_indices_len`, `render_landscape_mesh_indices_ptr`, `render_landscape_mesh_surface_len`, `render_landscape_mesh_surface_ptr`, `render_landscape_mesh_vertices_len`, `render_landscape_mesh_vertices_ptr`, `render_landscape_new`, `render_landscape_readouts`, `render_landscape_readouts_ptr`, `render_landscape_reset`, `render_landscape_set_air`, `render_landscape_set_debug_rings`, `render_landscape_set_pose`, `render_landscape_set_rain`, `render_landscape_set_sky`, `render_landscape_set_view`, `render_landscape_set_world`, `render_landscape_step`, `render_landscape_texture_count`, `render_landscape_texture_height`, `render_landscape_texture_pixels_len`, `render_landscape_texture_pixels_ptr`, `render_landscape_texture_srgb`, `render_landscape_texture_width` |
| materials | `render_materials_check_lights`, `render_materials_commands_ptr`, `render_materials_encode`, `render_materials_free`, `render_materials_mesh_count`, `render_materials_mesh_indices_len`, `render_materials_mesh_indices_ptr`, `render_materials_mesh_surface_len`, `render_materials_mesh_surface_ptr`, `render_materials_mesh_vertices_len`, `render_materials_mesh_vertices_ptr`, `render_materials_new`, `render_materials_orbit`, `render_materials_photo_still`, `render_materials_readouts`, `render_materials_readouts_ptr`, `render_materials_set_glass`, `render_materials_set_metal_film`, `render_materials_texture_count`, `render_materials_texture_height`, `render_materials_texture_pixels_len`, `render_materials_texture_pixels_ptr`, `render_materials_texture_srgb`, `render_materials_texture_width`, `render_materials_trace_camera`, `render_materials_trace_camera_ptr`, `render_materials_trace_scene_pack`, `render_materials_trace_scene_pack_len`, `render_materials_trace_scene_pack_ptr`, `render_materials_zoom` |
| model | `render_model_commands_ptr`, `render_model_encode`, `render_model_free`, `render_model_mesh_count`, `render_model_mesh_indices_len`, `render_model_mesh_indices_ptr`, `render_model_mesh_surface_len`, `render_model_mesh_surface_ptr`, `render_model_mesh_vertices_len`, `render_model_mesh_vertices_ptr`, `render_model_new`, `render_model_orbit`, `render_model_readouts`, `render_model_readouts_ptr`, `render_model_texture_count`, `render_model_texture_height`, `render_model_texture_pixels_len`, `render_model_texture_pixels_ptr`, `render_model_texture_srgb`, `render_model_texture_width`, `render_model_zoom` |
| night | `render_night_advance`, `render_night_commands_ptr`, `render_night_encode`, `render_night_free`, `render_night_mesh_count`, `render_night_mesh_indices_len`, `render_night_mesh_indices_ptr`, `render_night_mesh_vertices_len`, `render_night_mesh_vertices_ptr`, `render_night_new`, `render_night_orbit`, `render_night_readouts`, `render_night_readouts_ptr`, `render_night_zoom` |
| obscura | `render_obscura_commands_ptr`, `render_obscura_encode`, `render_obscura_free`, `render_obscura_mesh_count`, `render_obscura_mesh_indices_len`, `render_obscura_mesh_indices_ptr`, `render_obscura_mesh_vertices_len`, `render_obscura_mesh_vertices_ptr`, `render_obscura_new`, `render_obscura_orbit`, `render_obscura_readouts`, `render_obscura_readouts_ptr`, `render_obscura_texture_count`, `render_obscura_texture_height`, `render_obscura_texture_pixels_len`, `render_obscura_texture_pixels_ptr`, `render_obscura_texture_srgb`, `render_obscura_texture_width`, `render_obscura_zoom` |
| photo | `render_photo_begin`, `render_photo_max_spp`, `render_photo_noise_estimate`, `render_photo_noise_target`, `render_photo_pixels_len`, `render_photo_pixels_ptr`, `render_photo_progress`, `render_photo_scene`, `render_photo_step` |
| shadows | `render_shadows_commands_ptr`, `render_shadows_encode`, `render_shadows_free`, `render_shadows_mesh_count`, `render_shadows_mesh_indices_len`, `render_shadows_mesh_indices_ptr`, `render_shadows_mesh_vertices_len`, `render_shadows_mesh_vertices_ptr`, `render_shadows_new`, `render_shadows_orbit`, `render_shadows_readouts`, `render_shadows_readouts_ptr`, `render_shadows_zoom` |
| sun | `render_sun_commands_ptr`, `render_sun_encode`, `render_sun_free`, `render_sun_mesh_count`, `render_sun_mesh_indices_len`, `render_sun_mesh_indices_ptr`, `render_sun_mesh_vertices_len`, `render_sun_mesh_vertices_ptr`, `render_sun_new`, `render_sun_orbit`, `render_sun_readouts`, `render_sun_readouts_ptr`, `render_sun_set`, `render_sun_zoom` |
| textures | `render_bake_procedural`, `render_bake_procedural_ptr` |
| tier | `render_tier_classify` |
| weather | `render_weather_cloud_info`, `render_weather_cloud_info_ptr`, `render_weather_cloud_volume_len`, `render_weather_cloud_volume_ptr`, `render_weather_cloud_volume_size`, `render_weather_commands_ptr`, `render_weather_encode`, `render_weather_free`, `render_weather_mesh_count`, `render_weather_mesh_indices_len`, `render_weather_mesh_indices_ptr`, `render_weather_mesh_vertices_len`, `render_weather_mesh_vertices_ptr`, `render_weather_new`, `render_weather_orbit`, `render_weather_readouts`, `render_weather_readouts_ptr`, `render_weather_set`, `render_weather_set_altitude`, `render_weather_set_view`, `render_weather_tick`, `render_weather_zoom` |
| world | `render_world_commands_ptr`, `render_world_encode`, `render_world_free`, `render_world_load_rock`, `render_world_look`, `render_world_mesh_count`, `render_world_mesh_indices_len`, `render_world_mesh_indices_ptr`, `render_world_mesh_surface_len`, `render_world_mesh_surface_ptr`, `render_world_mesh_vertices_len`, `render_world_mesh_vertices_ptr`, `render_world_new`, `render_world_readouts`, `render_world_readouts_ptr`, `render_world_set_door`, `render_world_set_hour`, `render_world_set_place`, `render_world_set_pose`, `render_world_step`, `render_world_stream_step`, `render_world_texture_count`, `render_world_texture_height`, `render_world_texture_pixels_len`, `render_world_texture_pixels_ptr`, `render_world_texture_srgb`, `render_world_texture_width` |

### circuits: `simbiguity_circuits_wasm.wasm`, `engines/circuits.js`

| Group | Exports |
|---|---|
| status | `circuits_abi_version`, `circuits_last_error_len`, `circuits_last_error_ptr` |
| determinism | `circuits_det_probe`, `circuits_det_replay`, `circuits_fingerprint` |
| memory | `circuits_mem_alloc`, `circuits_mem_free`, `circuits_out_len`, `circuits_out_ptr` |
| circuit | `circuits_bulb_brightness`, `circuits_bulb_kelvin`, `circuits_bulb_lumens`, `circuits_free`, `circuits_has_solution`, `circuits_new`, `circuits_node`, `circuits_replace_bulb`, `circuits_results_len`, `circuits_results_ptr`, `circuits_set_integrator`, `circuits_set_value`, `circuits_solve`, `circuits_state_of_charge`, `circuits_step`, `circuits_toggle` |
| parts | `circuits_add_battery`, `circuits_add_bjt`, `circuits_add_bulb`, `circuits_add_capacitor`, `circuits_add_cell`, `circuits_add_cell_at`, `circuits_add_diode`, `circuits_add_inductor`, `circuits_add_led`, `circuits_add_opamp`, `circuits_add_resistor`, `circuits_add_signal`, `circuits_add_switch`, `circuits_add_tungsten_bulb`, `circuits_add_vcvs`, `circuits_add_wire` |
| issues | `circuits_issue_kind`, `circuits_issue_message`, `circuits_issue_part` |
| probes | `circuits_sim_add_probe`, `circuits_sim_probe_samples_len`, `circuits_sim_probe_samples_ptr`, `circuits_sim_time` |
| plot | `circuits_plot_commands_len`, `circuits_plot_commands_ptr`, `circuits_plot_draw`, `circuits_plot_labels_len`, `circuits_plot_labels_ptr`, `circuits_plot_mesh_count`, `circuits_plot_mesh_indices_len`, `circuits_plot_mesh_indices_ptr`, `circuits_plot_mesh_vertices_len`, `circuits_plot_mesh_vertices_ptr`, `circuits_plot_push`, `circuits_plot_push2` |

### circuits view: `simbiguity_circuits_view_wasm.wasm`, `engines/circuits-view.js`

| Group | Exports |
|---|---|
| status | `circuits_view_abi_version`, `circuits_view_last_error_len`, `circuits_view_last_error_ptr` |
| determinism | `circuits_view_det_probe`, `circuits_view_det_replay`, `circuits_view_fingerprint` |
| memory | `circuits_view_mem_alloc`, `circuits_view_mem_free`, `circuits_view_out_len`, `circuits_view_out_ptr` |
| 3D circuit | `circuits_view_add_probe`, `circuits_view_advance`, `circuits_view_commands_ptr`, `circuits_view_encode`, `circuits_view_free`, `circuits_view_new`, `circuits_view_new_from_layout`, `circuits_view_orbit`, `circuits_view_part_count`, `circuits_view_part_kind`, `circuits_view_pick`, `circuits_view_probe_samples_len`, `circuits_view_probe_samples_ptr`, `circuits_view_readouts`, `circuits_view_readouts_ptr`, `circuits_view_replace_bulb`, `circuits_view_seek`, `circuits_view_set_camera`, `circuits_view_set_volts`, `circuits_view_toggle`, `circuits_view_toggle_part`, `circuits_view_zoom` |
| meshes | `circuits_view_mesh_count`, `circuits_view_mesh_indices_len`, `circuits_view_mesh_indices_ptr`, `circuits_view_mesh_vertices_len`, `circuits_view_mesh_vertices_ptr`, `circuits_view_vertex_stride` |
| puzzle | `circuits_view_puzzle_goal_count`, `circuits_view_puzzle_goal_status`, `circuits_view_puzzle_goal_text`, `circuits_view_puzzle_issue_text`, `circuits_view_puzzle_level_count`, `circuits_view_puzzle_level_title`, `circuits_view_puzzle_load`, `circuits_view_puzzle_load_share`, `circuits_view_puzzle_part_cell`, `circuits_view_puzzle_pick_cell`, `circuits_view_puzzle_place`, `circuits_view_puzzle_redo`, `circuits_view_puzzle_remove`, `circuits_view_puzzle_reset`, `circuits_view_puzzle_share`, `circuits_view_puzzle_undo` |
| sandbox | `circuits_view_sandbox_issue_text`, `circuits_view_sandbox_load_share`, `circuits_view_sandbox_new`, `circuits_view_sandbox_part_cell`, `circuits_view_sandbox_part_info`, `circuits_view_sandbox_pick_cell`, `circuits_view_sandbox_place`, `circuits_view_sandbox_redo`, `circuits_view_sandbox_remove`, `circuits_view_sandbox_reset`, `circuits_view_sandbox_set_value`, `circuits_view_sandbox_share`, `circuits_view_sandbox_undo` |

### thermal: `simbiguity_thermal_wasm.wasm`, `engines/thermal.js`

| Group | Exports |
|---|---|
| status | `thermal_abi_version`, `thermal_last_error_len`, `thermal_last_error_ptr` |
| determinism | `thermal_det_probe`, `thermal_det_replay`, `thermal_fingerprint` |
| scene | `thermal_advance`, `thermal_draw`, `thermal_free`, `thermal_new`, `thermal_readouts`, `thermal_set_fin_params`, `thermal_set_heater`, `thermal_text_ptr` |
| drawing | `thermal_commands_len`, `thermal_commands_ptr`, `thermal_labels_len`, `thermal_labels_ptr`, `thermal_mesh_count`, `thermal_mesh_indices_len`, `thermal_mesh_indices_ptr`, `thermal_mesh_vertices_len`, `thermal_mesh_vertices_ptr` |

### chemistry: `simbiguity_chemistry_wasm.wasm`, `engines/chemistry.js`

| Group | Exports |
|---|---|
| status | `chemistry_abi_version`, `chemistry_last_error_len`, `chemistry_last_error_ptr` |
| determinism | `chemistry_det_probe`, `chemistry_det_replay`, `chemistry_fingerprint` |
| scene | `chemistry_advance`, `chemistry_draw`, `chemistry_free`, `chemistry_new`, `chemistry_readouts`, `chemistry_set_lamp`, `chemistry_text_ptr` |
| flames | `chemistry_flame_new`, `chemistry_set_door`, `chemistry_set_lens`, `chemistry_set_wick` |
| drawing | `chemistry_commands_len`, `chemistry_commands_ptr`, `chemistry_labels_len`, `chemistry_labels_ptr`, `chemistry_mesh_count`, `chemistry_mesh_indices_len`, `chemistry_mesh_indices_ptr`, `chemistry_mesh_vertices_len`, `chemistry_mesh_vertices_ptr` |

### colour: `simbiguity_colour_wasm.wasm`, `engines/colour.js`

Each scene call writes a JSON answer into the text buffer and returns its
length in bytes (negative on error). A light is a black-body temperature in
kelvin, or `0` for CIE daylight (D65).

| Group | Exports |
|---|---|
| status | `colour_abi_version`, `colour_last_error_len`, `colour_last_error_ptr` |
| determinism | `colour_det_probe`, `colour_det_replay`, `colour_fingerprint` |
| scenes | `colour_blackbody`, `colour_fading`, `colour_metamerism`, `colour_mixing`, `colour_palette`, `colour_text_ptr` |

### waves: `simbiguity_waves_wasm.wasm`, `engines/waves.js`

| Group | Exports |
|---|---|
| status | `waves_abi_version`, `waves_last_error_len`, `waves_last_error_ptr` |
| determinism | `waves_det_probe`, `waves_det_replay`, `waves_fingerprint` |
| instruments | `waves_advance`, `waves_audio_ptr`, `waves_excite`, `waves_free`, `waves_measured_fundamental`, `waves_measured_partial`, `waves_pipe_new`, `waves_record`, `waves_resonance`, `waves_sample_rate`, `waves_set_threads`, `waves_spectrum`, `waves_string_new`, `waves_threads` |
| ripple tank | `waves_tank_advance`, `waves_tank_closed_rect`, `waves_tank_double_slit`, `waves_tank_drum`, `waves_tank_measured_overtone_ratio`, `waves_tank_measured_spacing`, `waves_tank_predicted_overtone_ratio`, `waves_tank_predicted_spacing`, `waves_tank_reset_intensity`, `waves_tank_settle_time`, `waves_tank_time` |
| ocean | `waves_ocean_atlas_f16_ptr`, `waves_ocean_atlas_height`, `waves_ocean_atlas_ptr`, `waves_ocean_atlas_tex_id`, `waves_ocean_atlas_width`, `waves_ocean_buoy_height`, `waves_ocean_buoy_tilt_deg`, `waves_ocean_cmd_ptr`, `waves_ocean_detail_size`, `waves_ocean_dominant_wavelength`, `waves_ocean_encode`, `waves_ocean_fingerprint`, `waves_ocean_foam_coverage`, `waves_ocean_foam_tex_id`, `waves_ocean_foam_tex_ptr`, `waves_ocean_foam_tex_size`, `waves_ocean_free`, `waves_ocean_height_at`, `waves_ocean_is_float_atlas`, `waves_ocean_mesh_count`, `waves_ocean_mesh_indices_len`, `waves_ocean_mesh_indices_ptr`, `waves_ocean_mesh_vertices_len`, `waves_ocean_mesh_vertices_ptr`, `waves_ocean_new`, `waves_ocean_normal_map_ptr`, `waves_ocean_normal_tex_id`, `waves_ocean_phase_speed`, `waves_ocean_roughness_map_ptr`, `waves_ocean_roughness_tex_id`, `waves_ocean_set_camera`, `waves_ocean_set_params`, `waves_ocean_set_shore`, `waves_ocean_set_weather_wind`, `waves_ocean_significant_height`, `waves_ocean_step`, `waves_ocean_velocity_y_at`, `waves_ocean_wind_speed` |
| pictures | `waves_image_height`, `waves_image_ptr`, `waves_image_width`, `waves_render_line`, `waves_render_spectrum`, `waves_render_tank` |

### audio: `simbiguity_audio_wasm.wasm`, `engines/audio.js`

| Group | Exports |
|---|---|
| status | `audio_abi_version`, `audio_last_error_len`, `audio_last_error_ptr` |
| determinism | `audio_det_probe`, `audio_det_replay`, `audio_fingerprint` |
| room | `audio_load_layout`, `audio_material_count`, `audio_material_id_len`, `audio_material_id_ptr`, `audio_portal_count`, `audio_reset`, `audio_room_count`, `audio_set_compare_rooms`, `audio_set_door`, `audio_set_listener`, `audio_set_portal`, `audio_set_room`, `audio_set_source` |
| sound | `audio_hear`, `audio_heard_ptr`, `audio_impact`, `audio_impact_impulse`, `audio_impulse`, `audio_rt60`, `audio_sample_rate`, `audio_samples_ptr` |
| contact sounds | `audio_contact_drop`, `audio_contact_latch`, `audio_contact_roll`, `audio_contact_roll_end`, `audio_contact_slide`, `audio_contact_strike`, `audio_contact_tick` |
| world soundscape | `audio_world_bank_count`, `audio_world_bank_len`, `audio_world_bank_ptr`, `audio_world_events_ptr`, `audio_world_ir_count`, `audio_world_ir_len`, `audio_world_ir_ptr`, `audio_world_layout_buf`, `audio_world_load`, `audio_world_set_portal`, `audio_world_step` |
| pictures | `audio_image_height`, `audio_image_ptr`, `audio_image_width`, `audio_render_plan`, `audio_render_rt60` |

### house: `simbiguity_house_wasm.wasm`, `engines/house.js`

| Group | Exports |
|---|---|
| status | `house_abi_version`, `house_last_error_len`, `house_last_error_ptr` |
| determinism | `house_det_probe`, `house_det_replay`, `house_fingerprint` |
| memory | `house_mem_alloc`, `house_mem_free` |
| walk-through | `house_acoustic_layout_len`, `house_acoustic_layout_ptr`, `house_bake_probes`, `house_door_count`, `house_focus_m`, `house_free`, `house_invalidate_segments`, `house_load_scanned_model`, `house_look`, `house_new`, `house_new_with_seed`, `house_new_with_seed_lazy`, `house_pose`, `house_readouts`, `house_readouts_ptr`, `house_render_scale`, `house_set_autofocus`, `house_set_door`, `house_set_gpu_driven`, `house_set_head_bob`, `house_set_lived_in`, `house_set_pose`, `house_set_render_scale`, `house_set_resolution_bounds`, `house_set_surface_detail`, `house_set_texture_budget`, `house_set_view`, `house_step_exposure`, `house_step_exposure_rgb`, `house_step_resolution`, `house_walk` |
| drawing | `house_commands_ptr`, `house_encode`, `house_mesh_count`, `house_mesh_indices_len`, `house_mesh_indices_ptr`, `house_mesh_surface_len`, `house_mesh_surface_ptr`, `house_mesh_vertices_len`, `house_mesh_vertices_ptr`, `house_mesh_wear_len`, `house_mesh_wear_ptr`, `house_photo_max_spp`, `house_photo_noise_estimate`, `house_photo_noise_target`, `house_photo_still`, `house_texture_bindings_len`, `house_texture_bindings_ptr`, `house_texture_count`, `house_texture_height`, `house_texture_needs_len`, `house_texture_needs_ptr`, `house_texture_pixels_len`, `house_texture_pixels_ptr`, `house_texture_srgb`, `house_texture_width`, `house_trace_camera`, `house_trace_camera_ptr`, `house_trace_scene_pack`, `house_trace_scene_pack_len`, `house_trace_scene_pack_ptr`, `house_trace_scene_refit` |

### walk: `simbiguity_walk_wasm.wasm`, `engines/walk.js`

| Group | Exports |
|---|---|
| status | `walk_abi_version`, `walk_last_error_len`, `walk_last_error_ptr` |
| determinism | `walk_det_probe`, `walk_det_replay`, `walk_fingerprint` |
| walking | `walk_acoustic_layout_len`, `walk_acoustic_layout_ptr`, `walk_advance`, `walk_free`, `walk_look`, `walk_lum_buf_ptr`, `walk_new`, `walk_readouts`, `walk_readouts_ptr`, `walk_render_scale`, `walk_set_input`, `walk_set_pose`, `walk_set_render_scale`, `walk_set_resolution_bounds`, `walk_step_exposure`, `walk_step_exposure_rgb`, `walk_step_resolution`, `walk_target_label_len`, `walk_target_label_ptr` |
| props | `walk_push`, `walk_reset_props`, `walk_set_ramp_wetness` |
| drawing | `walk_commands_ptr`, `walk_encode`, `walk_mesh_count`, `walk_mesh_indices_len`, `walk_mesh_indices_ptr`, `walk_mesh_surface_len`, `walk_mesh_surface_ptr`, `walk_mesh_vertices_len`, `walk_mesh_vertices_ptr`, `walk_texture_count`, `walk_texture_height`, `walk_texture_pixels_len`, `walk_texture_pixels_ptr`, `walk_texture_srgb`, `walk_texture_width` |

### fluids: `simbiguity_fluids_wasm.wasm`, `engines/fluids.js`

| Group | Exports |
|---|---|
| status | `fluids_abi_version`, `fluids_last_error_len`, `fluids_last_error_ptr` |
| determinism | `fluids_det_probe`, `fluids_det_replay`, `fluids_fingerprint` |
| simulation | `fluids_advance`, `fluids_dt`, `fluids_free`, `fluids_last_iterations`, `fluids_readouts`, `fluids_readouts_ptr`, `fluids_set_threads`, `fluids_threads` |
| smoke rooms | `fluids_room_commands_ptr`, `fluids_room_encode`, `fluids_room_gpu_params`, `fluids_room_gpu_params_ptr`, `fluids_room_new`, `fluids_room_new_scaled`, `fluids_room_orbit`, `fluids_room_volume`, `fluids_room_volume_dim`, `fluids_room_volume_ptr`, `fluids_room_zoom` |
| drawing | `fluids_mesh_count`, `fluids_mesh_indices_len`, `fluids_mesh_indices_ptr`, `fluids_mesh_vertices_len`, `fluids_mesh_vertices_ptr` |
| stir tank | `fluids_image_height`, `fluids_image_ptr`, `fluids_image_width`, `fluids_tank_new`, `fluids_tank_new_cylinder`, `fluids_tank_new_scaled`, `fluids_tank_render`, `fluids_tank_set_reynolds`, `fluids_tank_stir`, `fluids_tank_strouhal`, `fluids_tank_swirl`, `fluids_tank_williamson_strouhal` |
| liquid pools | `fluids_pool_drop`, `fluids_pool_new`, `fluids_pool_new_scaled`, `fluids_pool_render`, `fluids_pool_set_debug` (the picture is read with the stir tank's `fluids_image_*`) |
| 3D liquid surfaces | `fluids_surface_commands_ptr`, `fluids_surface_dim`, `fluids_surface_drop`, `fluids_surface_encode`, `fluids_surface_new`, `fluids_surface_new_scaled`, `fluids_surface_orbit`, `fluids_surface_zoom` (static enclosure and placeholder water meshes are read with `fluids_mesh_*`) |

### moisture: `simbiguity_moisture_wasm.wasm`, `engines/moisture.js`

| Group | Exports |
|---|---|
| status | `moisture_abi_version`, `moisture_last_error_len`, `moisture_last_error_ptr` |
| determinism | `moisture_det_probe`, `moisture_det_replay`, `moisture_fingerprint` |
| simulation | `moisture_advance`, `moisture_drip`, `moisture_drip_screen`, `moisture_free`, `moisture_new`, `moisture_orbit`, `moisture_readouts`, `moisture_set_air`, `moisture_text_ptr`, `moisture_zoom` |
| drawing | `moisture_commands_ptr`, `moisture_encode`, `moisture_mesh_count`, `moisture_mesh_indices_len`, `moisture_mesh_indices_ptr`, `moisture_mesh_surface_len`, `moisture_mesh_surface_ptr`, `moisture_mesh_vertices_len`, `moisture_mesh_vertices_ptr`, `moisture_texture_count`, `moisture_texture_height`, `moisture_texture_pixels_len`, `moisture_texture_pixels_ptr`, `moisture_texture_srgb`, `moisture_texture_width` |

### flocks: `simbiguity_flocks_wasm.wasm`, `engines/flocks.js`

| Group | Exports |
|---|---|
| status | `flocks_abi_version`, `flocks_last_error_len`, `flocks_last_error_ptr` |
| determinism | `flocks_det_probe`, `flocks_det_replay`, `flocks_fingerprint` |
| simulation | `flocks_free`, `flocks_new`, `flocks_orbit`, `flocks_order_parameter`, `flocks_readouts`, `flocks_set_noise`, `flocks_set_predator_active`, `flocks_set_predator_pursue`, `flocks_set_wind`, `flocks_steer_predator`, `flocks_steer_predator_screen`, `flocks_step`, `flocks_text_ptr`, `flocks_transforms_len`, `flocks_transforms_ptr`, `flocks_zoom` |
| drawing | `flocks_commands_ptr`, `flocks_encode`, `flocks_mesh_count`, `flocks_mesh_indices_len`, `flocks_mesh_indices_ptr`, `flocks_mesh_vertices_len`, `flocks_mesh_vertices_ptr` |
| plot | `flocks_chart_commands_len`, `flocks_chart_commands_ptr`, `flocks_chart_draw`, `flocks_chart_labels_len`, `flocks_chart_labels_ptr`, `flocks_chart_mesh_count`, `flocks_chart_mesh_indices_len`, `flocks_chart_mesh_indices_ptr`, `flocks_chart_mesh_vertices_len`, `flocks_chart_mesh_vertices_ptr` |

### terrain: `simbiguity_terrain_wasm.wasm`, `engines/terrain.js`

| Group | Exports |
|---|---|
| status | `terrain_abi_version`, `terrain_last_error_len`, `terrain_last_error_ptr` |
| determinism | `terrain_det_probe`, `terrain_det_replay`, `terrain_fingerprint` |
| simulation | `terrain_free`, `terrain_hash`, `terrain_new`, `terrain_new_preset`, `terrain_reset`, `terrain_set_uplift`, `terrain_size`, `terrain_step`, `terrain_storm_seconds`, `terrain_storm_step`, `terrain_years` |
| fields | `terrain_flow_ptr`, `terrain_heights_len`, `terrain_heights_ptr`, `terrain_lake_mask_ptr`, `terrain_layers_ptr`, `terrain_river_mask_ptr`, `terrain_sediment_ptr`, `terrain_water_ptr` |
| drawing | `terrain_commands_ptr`, `terrain_encode`, `terrain_look`, `terrain_mesh_count`, `terrain_mesh_indices_len`, `terrain_mesh_indices_ptr`, `terrain_mesh_vertices_len`, `terrain_mesh_vertices_ptr`, `terrain_move`, `terrain_readouts`, `terrain_readouts_ptr`, `terrain_set_debug_rings`, `terrain_set_sky`, `terrain_set_view` |

### plants: `simbiguity_plants_wasm.wasm`, `engines/plants.js`

| Group | Exports |
|---|---|
| status | `plants_abi_version`, `plants_last_error_len`, `plants_last_error_ptr` |
| determinism | `plants_det_probe`, `plants_det_replay`, `plants_fingerprint` |
| simulation | `plants_fall_drop_single`, `plants_fall_instance_count`, `plants_fall_instances_len`, `plants_fall_instances_ptr`, `plants_fall_set_mode`, `plants_fall_step`, `plants_fall_trajectory_len`, `plants_fall_trajectory_ptr`, `plants_free`, `plants_grow_year`, `plants_new`, `plants_orbit`, `plants_readouts`, `plants_reset_roots`, `plants_rings_bake_end_grain`, `plants_rings_bake_plank`, `plants_rings_compute`, `plants_rings_pixels_ptr`, `plants_set_age`, `plants_set_competition`, `plants_set_drought`, `plants_set_season`, `plants_set_species`, `plants_set_sun_hour`, `plants_set_wind`, `plants_step_roots`, `plants_step_wind`, `plants_text_ptr`, `plants_water_soil`, `plants_zoom` |
| drawing | `plants_commands_ptr`, `plants_encode`, `plants_mesh_count`, `plants_mesh_indices_len`, `plants_mesh_indices_ptr`, `plants_mesh_version`, `plants_mesh_vertices_len`, `plants_mesh_vertices_ptr`, `plants_root_segments_len`, `plants_root_segments_ptr`, `plants_soil_dims`, `plants_soil_moisture_len`, `plants_soil_moisture_ptr` |
| plot | `plants_chart_commands_len`, `plants_chart_commands_ptr`, `plants_chart_draw`, `plants_chart_labels_len`, `plants_chart_labels_ptr`, `plants_chart_mesh_count`, `plants_chart_mesh_indices_len`, `plants_chart_mesh_indices_ptr`, `plants_chart_mesh_vertices_len`, `plants_chart_mesh_vertices_ptr` |
| forest | `plants_forest_commands_len`, `plants_forest_commands_ptr`, `plants_forest_disturb_rect`, `plants_forest_encode`, `plants_forest_fallen_len`, `plants_forest_fallen_ptr`, `plants_forest_fell_at`, `plants_forest_fingerprint`, `plants_forest_free`, `plants_forest_history_len`, `plants_forest_history_ptr`, `plants_forest_inspect_tree`, `plants_forest_instances_len`, `plants_forest_instances_ptr`, `plants_forest_light_grid_len`, `plants_forest_light_grid_ptr`, `plants_forest_mesh_count`, `plants_forest_mesh_indices_len`, `plants_forest_mesh_indices_ptr`, `plants_forest_mesh_surface_len`, `plants_forest_mesh_surface_ptr`, `plants_forest_mesh_version`, `plants_forest_mesh_vertices_len`, `plants_forest_mesh_vertices_ptr`, `plants_forest_new`, `plants_forest_orbit`, `plants_forest_pick`, `plants_forest_pick_x`, `plants_forest_pick_z`, `plants_forest_readouts`, `plants_forest_set_camera`, `plants_forest_set_hillside`, `plants_forest_set_season`, `plants_forest_set_sun_hour`, `plants_forest_set_year`, `plants_forest_step`, `plants_forest_storm`, `plants_forest_text_ptr`, `plants_forest_texture_bindings`, `plants_forest_texture_count`, `plants_forest_texture_height`, `plants_forest_texture_pixels_len`, `plants_forest_texture_pixels_ptr`, `plants_forest_texture_srgb`, `plants_forest_texture_version`, `plants_forest_texture_width`, `plants_forest_zoom` |

### snow: `simbiguity_snow_wasm.wasm`, `engines/snow.js`

| Group | Exports |
|---|---|
| status | `snow_abi_version`, `snow_last_error_len`, `snow_last_error_ptr` |
| determinism | `snow_det_probe`, `snow_det_replay` |
| simulation | `snow_advance`, `snow_fingerprint`, `snow_free`, `snow_new`, `snow_orbit`, `snow_readouts`, `snow_set_precip`, `snow_set_temp`, `snow_text_ptr`, `snow_zoom` |
| drawing | `snow_commands_ptr`, `snow_encode`, `snow_mesh_count`, `snow_mesh_indices_len`, `snow_mesh_indices_ptr`, `snow_mesh_surface_len`, `snow_mesh_surface_ptr`, `snow_mesh_vertices_len`, `snow_mesh_vertices_ptr`, `snow_texture_count`, `snow_texture_height`, `snow_texture_pixels_len`, `snow_texture_pixels_ptr`, `snow_texture_srgb`, `snow_texture_width` |
| crystal | `snow_crystal_clear_path`, `snow_crystal_fingerprint`, `snow_crystal_free`, `snow_crystal_new`, `snow_crystal_pixels_ptr`, `snow_crystal_push_layer`, `snow_crystal_readouts`, `snow_crystal_render`, `snow_crystal_reset`, `snow_crystal_run_path`, `snow_crystal_set_conditions`, `snow_crystal_step`, `snow_crystal_text_ptr` |

### ciphers: `simbiguity_ciphers_wasm.wasm`, `engines/ciphers.js`

| Group | Exports |
|---|---|
| status | `ciphers_abi_version`, `ciphers_alloc`, `ciphers_free`, `ciphers_out_len`, `ciphers_out_ptr`, `ciphers_fits_ptr` |
| determinism | `ciphers_det_probe`, `ciphers_det_replay`, `ciphers_fingerprint` |
| simulation | `ciphers_column_fit`, `ciphers_decipher_keyword`, `ciphers_decipher_shift`, `ciphers_encipher_keyword`, `ciphers_encipher_shift`, `ciphers_english_fit`, `ciphers_english_frequencies`, `ciphers_estimate_key_length`, `ciphers_index_of_coincidence`, `ciphers_letter_frequencies`, `ciphers_recover_key` |

### life: `simbiguity_life_wasm.wasm`, `engines/life.js`

| Group | Exports |
|---|---|
| status | `life_abi_version`, `life_last_error_len`, `life_last_error_ptr` |
| determinism | `life_det_probe`, `life_det_replay`, `life_fingerprint` |
| simulation | `life_free`, `life_new`, `life_readouts`, `life_run_season`, `life_set_cross`, `life_set_cycles`, `life_set_daisyworld`, `life_set_garden`, `life_set_spatial`, `life_spatial_action`, `life_spatial_rgba_len`, `life_spatial_rgba_ptr`, `life_step`, `life_text_ptr` |
| plot | `life_commands_len`, `life_commands_ptr`, `life_draw`, `life_labels_len`, `life_labels_ptr`, `life_mesh_count`, `life_mesh_indices_len`, `life_mesh_indices_ptr`, `life_mesh_vertices_len`, `life_mesh_vertices_ptr` |

### bioelectric: `simbiguity_bioelectric_wasm.wasm`, `engines/bioelectric.js`

| Group | Exports |
|---|---|
| status | `bioelectric_abi_version`, `bioelectric_last_error_len`, `bioelectric_last_error_ptr`, `bioelectric_out_len`, `bioelectric_out_ptr` |
| determinism | `bioelectric_det_probe`, `bioelectric_det_replay`, `bioelectric_fingerprint` |
| simulation | `bioelectric_head_eval`, `bioelectric_heart_eval`, `bioelectric_silent_eval` |

### hemodynamics: `simbiguity_hemodynamics_wasm.wasm`, `engines/hemodynamics.js`

| Group | Exports |
|---|---|
| status | `hemodynamics_abi_version`, `hemodynamics_alloc_f64`, `hemodynamics_free_f64`, `hemodynamics_last_error_len`, `hemodynamics_last_error_ptr`, `hemodynamics_metrics_ptr`, `hemodynamics_out_len`, `hemodynamics_out_ptr` |
| determinism | `hemodynamics_det_probe`, `hemodynamics_det_replay`, `hemodynamics_fingerprint` |
| simulation | `hemodynamics_balloon_simulate`, `hemodynamics_hrf_convolve_block`, `hemodynamics_hrf_convolve_events`, `hemodynamics_hrf_deconvolve`, `hemodynamics_hrf_eval`, `hemodynamics_windkessel_simulate` |

### signals: `simbiguity_signals_wasm.wasm`, `engines/signals.js`

| Group | Exports |
|---|---|
| status | `signals_abi_version`, `signals_last_error_len`, `signals_last_error_ptr`, `signals_out_len`, `signals_out_ptr` |
| determinism | `signals_det_probe`, `signals_det_replay`, `signals_fingerprint` |
| simulation | `signals_alias_eval`, `signals_epochs_eval`, `signals_filter_eval`, `signals_sync_eval` |

### neurons: `simbiguity_neurons_wasm.wasm`, `engines/neurons.js`

| Group | Exports |
|---|---|
| status | `neurons_abi_version`, `neurons_alloc_f64`, `neurons_free_f64`, `neurons_last_error_len`, `neurons_last_error_ptr`, `neurons_metrics_ptr`, `neurons_out_len`, `neurons_out_ptr` |
| determinism | `neurons_det_probe`, `neurons_det_replay`, `neurons_fingerprint` |
| simulation | `neurons_axon_helmholtz`, `neurons_axon_propagate`, `neurons_hh_simulate`, `neurons_lif_fi_curve`, `neurons_network_oscillator` |

### perception: `simbiguity_perception_wasm.wasm`, `engines/perception.js`

| Group | Exports |
|---|---|
| status | `perception_abi_version`, `perception_alloc_f64`, `perception_free_f64`, `perception_last_error_len`, `perception_last_error_ptr`, `perception_out_len`, `perception_out_ptr` |
| determinism | `perception_det_probe`, `perception_det_replay`, `perception_fingerprint` |
| simulation | `perception_donders_from_samples`, `perception_reaction_eval`, `perception_retinotopy_compare`, `perception_retinotopy_forward`, `perception_retinotopy_inverse`, `perception_retinotopy_point`, `perception_sdt_eval`, `perception_sdt_from_rates`, `perception_staircase_replay`, `perception_staircase_run`, `perception_weber_eval` |

### rhythms: `simbiguity_rhythms_wasm.wasm`, `engines/rhythms.js`

| Group | Exports |
|---|---|
| status | `rhythms_abi_version`, `rhythms_last_error_len`, `rhythms_last_error_ptr`, `rhythms_out_len`, `rhythms_out_ptr` |
| determinism | `rhythms_det_probe`, `rhythms_det_replay`, `rhythms_fingerprint` |
| simulation | `rhythms_cortex_eval`, `rhythms_fireflies_eval`, `rhythms_fireflies_live_init`, `rhythms_fireflies_live_step`, `rhythms_fireflies_torch_pulse`, `rhythms_kuramoto_eval`, `rhythms_kuramoto_live_init`, `rhythms_kuramoto_live_step`, `rhythms_pair_eval`, `rhythms_pair_live_init`, `rhythms_pair_live_step`, `rhythms_wilson_cowan_eval` |

### learn: `simbiguity_learn_wasm.wasm`, `engines/learn.js`

| Group | Exports |
|---|---|
| status | `learn_abi_version`, `learn_last_error_len`, `learn_last_error_ptr`, `learn_metrics_ptr`, `learn_out_len`, `learn_out_ptr` |
| determinism | `learn_det_probe`, `learn_det_replay`, `learn_fingerprint` |
| simulation | `learn_masked_restore`, `learn_overfit_sweep`, `learn_probe_compare`, `learn_scaling_law` |

### turbid: `simbiguity_turbid_wasm.wasm`, `engines/turbid.js`

| Group | Exports |
|---|---|
| status | `turbid_abi_version`, `turbid_last_error_len`, `turbid_last_error_ptr`, `turbid_out_len`, `turbid_out_ptr` |
| determinism | `turbid_det_probe`, `turbid_det_replay`, `turbid_fingerprint` |
| simulation | `turbid_hand_eval`, `turbid_head_eval`, `turbid_slab_eval` |

### wind: `simbiguity_wind_wasm.wasm`, `engines/wind.js`

| Group | Exports |
|---|---|
| status | `wind_abi_version`, `wind_last_error_len`, `wind_last_error_ptr` |
| determinism | `wind_det_probe`, `wind_det_replay` |
| simulation | `wind_advance`, `wind_fingerprint`, `wind_free`, `wind_new`, `wind_new_with`, `wind_orbit`, `wind_pack_field_texture`, `wind_packed_field_ptr`, `wind_readouts`, `wind_set_roughness`, `wind_set_wind`, `wind_text_ptr`, `wind_zoom` |
| drawing | `wind_commands_ptr`, `wind_encode`, `wind_mesh_count`, `wind_mesh_indices_len`, `wind_mesh_indices_ptr`, `wind_mesh_surface_len`, `wind_mesh_surface_ptr`, `wind_mesh_version`, `wind_mesh_vertices_len`, `wind_mesh_vertices_ptr`, `wind_texture_count`, `wind_texture_height`, `wind_texture_pixels_len`, `wind_texture_pixels_ptr`, `wind_texture_srgb`, `wind_texture_width` |

### optics: `simbiguity_optics_wasm.wasm`, `engines/optics.js`

| Group | Exports |
|---|---|
| status | `optics_abi_version`, `optics_last_error_len`, `optics_last_error_ptr`, `optics_out_len`, `optics_out_ptr`, `optics_rgba_len`, `optics_rgba_ptr` |
| determinism | `optics_det_probe`, `optics_det_replay`, `optics_fingerprint` |
| simulation | `optics_caustics_eval_spectral`, `optics_caustics_orbit`, `optics_caustics_poke_at`, `optics_caustics_set_basin`, `optics_caustics_set_camera`, `optics_caustics_set_dispersion`, `optics_caustics_set_lens`, `optics_caustics_zoom`, `optics_fresnel_transmittance`, `optics_lenses_eval`, `optics_lenses_free`, `optics_lenses_new`, `optics_lenses_set_aberration`, `optics_lenses_set_anamorphic`, `optics_lenses_set_anamorphic_mirror`, `optics_lenses_set_bench`, `optics_lenses_set_magnifier`, `optics_lenses_set_raindrop`, `optics_lenses_set_spectacles`, `optics_pool_add_source`, `optics_pool_calm`, `optics_pool_depth_profile`, `optics_pool_drop`, `optics_pool_eval`, `optics_pool_free`, `optics_pool_new`, `optics_pool_set_lens`, `optics_pool_step` |
| drawing | `optics_caustics_cmd_len`, `optics_caustics_cmd_ptr`, `optics_caustics_mesh_count`, `optics_caustics_mesh_indices_len`, `optics_caustics_mesh_indices_ptr`, `optics_caustics_mesh_surface_len`, `optics_caustics_mesh_surface_ptr`, `optics_caustics_mesh_vertices_len`, `optics_caustics_mesh_vertices_ptr`, `optics_caustics_render_frame`, `optics_caustics_texture_count`, `optics_caustics_texture_height`, `optics_caustics_texture_len`, `optics_caustics_texture_ptr`, `optics_caustics_texture_srgb`, `optics_caustics_texture_width` |

### rivers: `simbiguity_rivers_wasm.wasm`, `engines/rivers.js`

| Group | Exports |
|---|---|
| status | `rivers_abi_version`, `rivers_bed_ptr`, `rivers_cell_size`, `rivers_depth_ptr`, `rivers_froude_ptr`, `rivers_height`, `rivers_last_error_len`, `rivers_last_error_ptr`, `rivers_readouts_len`, `rivers_readouts_ptr`, `rivers_vx_ptr`, `rivers_vz_ptr`, `rivers_width` |
| determinism | `rivers_det_probe`, `rivers_det_replay` |
| simulation | `rivers_breach_dam`, `rivers_click_terrain`, `rivers_fingerprint`, `rivers_new`, `rivers_orbit`, `rivers_set_camera`, `rivers_set_manning`, `rivers_set_overlay`, `rivers_set_rain`, `rivers_set_weir`, `rivers_step`, `rivers_zoom` |
| drawing | `rivers_commands_ptr`, `rivers_mesh_count`, `rivers_mesh_indices_len`, `rivers_mesh_indices_ptr`, `rivers_mesh_surface_len`, `rivers_mesh_surface_ptr`, `rivers_mesh_version`, `rivers_mesh_vertices_len`, `rivers_mesh_vertices_ptr`, `rivers_render_frame`, `rivers_terrain_version`, `rivers_texture_count`, `rivers_texture_height`, `rivers_texture_len`, `rivers_texture_ptr`, `rivers_texture_srgb`, `rivers_texture_version`, `rivers_texture_width`, `rivers_water_mesh_version` |

### weather: `simbiguity_weather_wasm.wasm`, `engines/weather.js`

| Group | Exports |
|---|---|
| status | `weather_abi_version`, `weather_last_error_len`, `weather_last_error_ptr`, `weather_out_len`, `weather_out_ptr` |
| determinism | `weather_det_probe`, `weather_det_replay`, `weather_fingerprint` |
| simulation | `weather_jar_eval`, `weather_night_eval`, `weather_parcel_eval` |
| 3D scene | `weather_clouds_orbit`, `weather_clouds_scene_free`, `weather_clouds_scene_new`, `weather_clouds_set_night`, `weather_clouds_set_parcel`, `weather_clouds_tick`, `weather_clouds_zoom` |
| drawing | `weather_clouds_commands_ptr`, `weather_clouds_mesh_count`, `weather_clouds_mesh_indices_len`, `weather_clouds_mesh_indices_ptr`, `weather_clouds_mesh_surface_len`, `weather_clouds_mesh_surface_ptr`, `weather_clouds_mesh_vertices_len`, `weather_clouds_mesh_vertices_ptr`, `weather_clouds_render_frame`, `weather_clouds_texture_count`, `weather_clouds_texture_height`, `weather_clouds_texture_pixels_len`, `weather_clouds_texture_pixels_ptr`, `weather_clouds_texture_srgb`, `weather_clouds_texture_width`, `weather_clouds_volume_len`, `weather_clouds_volume_ptr`, `weather_clouds_volume_size` |

### sky: `simbiguity_sky_wasm.wasm`, `engines/sky.js`

| Group | Exports |
|---|---|
| status | `sky_abi_version`, `sky_last_error_len`, `sky_last_error_ptr`, `sky_out_len`, `sky_out_ptr` |
| determinism | `sky_det_probe`, `sky_det_replay`, `sky_fingerprint` |
| tides | `sky_tides_equilibrium`, `sky_tides_equilibrium_bulge_ring`, `sky_tides_station_constituents`, `sky_tides_station_predict` |
| night sky | `sky_night_sky` |

### locomotion: `simbiguity_locomotion_wasm.wasm`, `engines/locomotion.js`

| Group | Exports |
|---|---|
| status | `locomotion_abi_version`, `locomotion_last_error_len`, `locomotion_last_error_ptr`, `locomotion_out_len`, `locomotion_out_ptr` |
| determinism | `locomotion_det_probe`, `locomotion_det_replay`, `locomotion_fingerprint` |
| simulation | `locomotion_diagrams_eval`, `locomotion_eval`, `locomotion_ground_height`, `locomotion_live_init`, `locomotion_live_step` |
| 3D paddock | `locomotion_paddock_advance`, `locomotion_paddock_fingerprint`, `locomotion_paddock_free`, `locomotion_paddock_new`, `locomotion_paddock_orbit`, `locomotion_paddock_readouts`, `locomotion_paddock_set_camera_preset`, `locomotion_paddock_set_follow`, `locomotion_paddock_set_gait_override`, `locomotion_paddock_set_speed`, `locomotion_paddock_set_terrain`, `locomotion_paddock_text_ptr`, `locomotion_paddock_zoom` |
| drawing | `locomotion_paddock_commands_len`, `locomotion_paddock_commands_ptr`, `locomotion_paddock_encode`, `locomotion_paddock_mesh_count`, `locomotion_paddock_mesh_indices_len`, `locomotion_paddock_mesh_indices_ptr`, `locomotion_paddock_mesh_skin_len`, `locomotion_paddock_mesh_skin_ptr`, `locomotion_paddock_mesh_surface_len`, `locomotion_paddock_mesh_surface_ptr`, `locomotion_paddock_mesh_version`, `locomotion_paddock_mesh_vertices_len`, `locomotion_paddock_mesh_vertices_ptr`, `locomotion_paddock_texture_count`, `locomotion_paddock_texture_height`, `locomotion_paddock_texture_pixels_len`, `locomotion_paddock_texture_pixels_ptr`, `locomotion_paddock_texture_srgb`, `locomotion_paddock_texture_width` |

### lightning: `simbiguity_lightning_wasm.wasm`, `engines/lightning.js`

| Group | Exports |
|---|---|
| status | `lightning_abi_version`, `lightning_bolt_3d_segments`, `lightning_cell_size`, `lightning_cloud_volume_len`, `lightning_cloud_volume_ptr`, `lightning_cloud_volume_size`, `lightning_envelope_len`, `lightning_envelope_ptr`, `lightning_fractal_dim_3d`, `lightning_fractal_r2_3d`, `lightning_growth_done`, `lightning_height`, `lightning_last_error_len`, `lightning_last_error_ptr`, `lightning_potentials_ptr`, `lightning_readouts_len`, `lightning_readouts_ptr`, `lightning_segments_count`, `lightning_segments_ptr`, `lightning_structures_count`, `lightning_structures_ptr`, `lightning_width` |
| determinism | `lightning_det_probe`, `lightning_det_replay` |
| simulation | `lightning_begin_strike`, `lightning_fingerprint`, `lightning_new`, `lightning_new_incremental`, `lightning_orbit_camera`, `lightning_run_batch`, `lightning_set_flash_time`, `lightning_set_params`, `lightning_set_view_flags`, `lightning_step`, `lightning_step_growth`, `lightning_strike`, `lightning_tick`, `lightning_zoom_camera` |
| drawing | `lightning_commands_len`, `lightning_commands_ptr`, `lightning_mesh_count`, `lightning_mesh_indices_len`, `lightning_mesh_indices_ptr`, `lightning_mesh_surface_len`, `lightning_mesh_surface_ptr`, `lightning_mesh_version`, `lightning_mesh_vertices_len`, `lightning_mesh_vertices_ptr`, `lightning_render_frame`, `lightning_texture_count`, `lightning_texture_height`, `lightning_texture_pixels_len`, `lightning_texture_pixels_ptr`, `lightning_texture_srgb`, `lightning_texture_version`, `lightning_texture_width` |

### aeolian: `simbiguity_aeolian_wasm.wasm`, `engines/aeolian.js`

| Group | Exports |
|---|---|
| status | `aeolian_abi_version`, `aeolian_last_error_len`, `aeolian_last_error_ptr` |
| determinism | `aeolian_det_probe`, `aeolian_det_replay` |
| simulation | `aeolian_advance`, `aeolian_fingerprint`, `aeolian_flip_wind`, `aeolian_free`, `aeolian_new`, `aeolian_orbit`, `aeolian_readouts`, `aeolian_set_material`, `aeolian_set_wind`, `aeolian_text_ptr`, `aeolian_zoom` |
| drawing | `aeolian_commands_ptr`, `aeolian_encode`, `aeolian_mesh_count`, `aeolian_mesh_indices_len`, `aeolian_mesh_indices_ptr`, `aeolian_mesh_surface_len`, `aeolian_mesh_surface_ptr`, `aeolian_mesh_version`, `aeolian_mesh_vertices_len`, `aeolian_mesh_vertices_ptr`, `aeolian_texture_count`, `aeolian_texture_height`, `aeolian_texture_pixels_len`, `aeolian_texture_pixels_ptr`, `aeolian_texture_srgb`, `aeolian_texture_width` |

### lava: `simbiguity_lava_wasm.wasm`, `engines/lava.js`

| Group | Exports |
|---|---|
| status | `lava_abi_version`, `lava_last_error_len`, `lava_last_error_ptr` |
| determinism | `lava_det_probe`, `lava_det_replay` |
| simulation | `lava_advance`, `lava_fingerprint`, `lava_free`, `lava_new`, `lava_orbit`, `lava_readouts`, `lava_set_kind`, `lava_set_vent`, `lava_text_ptr`, `lava_zoom` |
| drawing | `lava_commands_ptr`, `lava_encode`, `lava_mesh_count`, `lava_mesh_indices_len`, `lava_mesh_indices_ptr`, `lava_mesh_surface_len`, `lava_mesh_surface_ptr`, `lava_mesh_version`, `lava_mesh_vertices_len`, `lava_mesh_vertices_ptr`, `lava_texture_count`, `lava_texture_height`, `lava_texture_pixels_len`, `lava_texture_pixels_ptr`, `lava_texture_srgb`, `lava_texture_version`, `lava_texture_width` |

### morphogenesis: `simbiguity_morphogenesis_wasm.wasm`, `engines/morphogenesis.js`

| Group | Exports |
|---|---|
| status | `morphogenesis_abi_version`, `morphogenesis_activator_ptr`, `morphogenesis_dispersion_len`, `morphogenesis_dispersion_ptr`, `morphogenesis_height`, `morphogenesis_last_error_len`, `morphogenesis_last_error_ptr`, `morphogenesis_preset_code`, `morphogenesis_preset_turing_unstable`, `morphogenesis_readouts_len`, `morphogenesis_readouts_ptr`, `morphogenesis_tail_activator_ptr`, `morphogenesis_tail_height`, `morphogenesis_tail_width`, `morphogenesis_width` |
| determinism | `morphogenesis_det_probe`, `morphogenesis_det_replay`, `morphogenesis_fingerprint` |
| simulation | `morphogenesis_new`, `morphogenesis_paint_spot`, `morphogenesis_set_diffusion_ratio`, `morphogenesis_set_gray_scott`, `morphogenesis_set_growth`, `morphogenesis_step` |

### stigmergy: `simbiguity_stigmergy_wasm.wasm`, `engines/stigmergy.js`

| Group | Exports |
|---|---|
| status | `stigmergy_abi_version`, `stigmergy_last_error_len`, `stigmergy_last_error_ptr` |
| determinism | `stigmergy_det_probe`, `stigmergy_det_replay` |
| simulation | `stigmergy_fingerprint`, `stigmergy_move_food`, `stigmergy_new`, `stigmergy_paint_obstacle`, `stigmergy_set_params`, `stigmergy_step` |
| buffers | `stigmergy_agents_count`, `stigmergy_agents_ptr`, `stigmergy_height`, `stigmergy_markers_count`, `stigmergy_markers_ptr`, `stigmergy_obstacles_ptr`, `stigmergy_readouts_len`, `stigmergy_readouts_ptr`, `stigmergy_trail_a_ptr`, `stigmergy_trail_b_len`, `stigmergy_trail_b_ptr`, `stigmergy_tubes_count`, `stigmergy_tubes_ptr`, `stigmergy_width` |

### wildfire: `simbiguity_wildfire_wasm.wasm`, `engines/wildfire.js`

| Group | Exports |
|---|---|
| status | `wildfire_abi_version`, `wildfire_arrival_ptr`, `wildfire_burn_ptr`, `wildfire_cell_size`, `wildfire_fingerprint`, `wildfire_flame_ptr`, `wildfire_fuel_ptr`, `wildfire_height`, `wildfire_heights_ptr`, `wildfire_intensity_ptr`, `wildfire_last_error_len`, `wildfire_last_error_ptr`, `wildfire_moisture_ptr`, `wildfire_readouts_len`, `wildfire_readouts_ptr`, `wildfire_width`, `wildfire_wind_x_ptr`, `wildfire_wind_z_ptr` |
| determinism | `wildfire_det_probe`, `wildfire_det_replay` |
| simulation | `wildfire_cut_firebreak`, `wildfire_drop_water`, `wildfire_ignite`, `wildfire_new`, `wildfire_set_moisture`, `wildfire_set_wind`, `wildfire_step` |
| camera & pick | `wildfire_orbit_camera`, `wildfire_pick`, `wildfire_pick_x`, `wildfire_pick_z`, `wildfire_zoom_camera` |
| render | `wildfire_commands_len`, `wildfire_commands_ptr`, `wildfire_mesh_count`, `wildfire_mesh_indices_len`, `wildfire_mesh_indices_ptr`, `wildfire_mesh_surface_len`, `wildfire_mesh_surface_ptr`, `wildfire_mesh_version`, `wildfire_mesh_vertices_len`, `wildfire_mesh_vertices_ptr`, `wildfire_render_frame`, `wildfire_texture_count`, `wildfire_texture_height`, `wildfire_texture_pixels_len`, `wildfire_texture_pixels_ptr`, `wildfire_texture_srgb`, `wildfire_texture_width` |
| swimming | `locomotion_swim_eval`, `locomotion_swim_live_init`, `locomotion_swim_live_step` |
| flight | `locomotion_fly_eval`, `locomotion_fly_live_init`, `locomotion_fly_live_step` |

### epidemics: `simbiguity_epidemics_wasm.wasm`, `engines/epidemics.js`

| Group | Exports |
|---|---|
| status | `epidemics_abi_version`, `epidemics_last_error_len`, `epidemics_last_error_ptr`, `epidemics_readouts_len`, `epidemics_readouts_ptr` |
| determinism | `epidemics_det_probe`, `epidemics_det_replay`, `epidemics_fingerprint` |
| simulation | `epidemics_free`, `epidemics_new`, `epidemics_step`, `epidemics_toggle_person` |
| buffers | `epidemics_cmp_statuses_ptr`, `epidemics_edge_count`, `epidemics_edges_ptr`, `epidemics_ensemble_ptr`, `epidemics_ensemble_runs`, `epidemics_ensemble_stride`, `epidemics_history_len`, `epidemics_history_ptr`, `epidemics_history_stride`, `epidemics_node_count`, `epidemics_node_positions_ptr`, `epidemics_statuses_ptr` |

### quakes: `simbiguity_quakes_wasm.wasm`, `engines/quakes.js`

| Group | Exports |
|---|---|
| status | `quakes_abi_version`, `quakes_last_error_len`, `quakes_last_error_ptr` |
| determinism | `quakes_det_probe`, `quakes_det_replay` |
| simulation | `quakes_drag_driver`, `quakes_fingerprint`, `quakes_new`, `quakes_orbit`, `quakes_pick`, `quakes_pick_x`, `quakes_pick_y`, `quakes_set_camera`, `quakes_set_params`, `quakes_set_station`, `quakes_set_time_scale`, `quakes_set_visual_gain`, `quakes_step`, `quakes_trigger_quake`, `quakes_zoom` |
| buffers | `quakes_blocks_count`, `quakes_blocks_ptr`, `quakes_buildings_len`, `quakes_buildings_ptr`, `quakes_grid_height`, `quakes_grid_width`, `quakes_hist_bins`, `quakes_hist_ptr`, `quakes_history_len`, `quakes_history_ptr`, `quakes_readouts_len`, `quakes_readouts_ptr`, `quakes_rupture_ptr`, `quakes_seismogram_ptr`, `quakes_seismogram_samples`, `quakes_stations_count`, `quakes_stations_ptr`, `quakes_stress_ptr` |
| drawing | `quakes_commands_len`, `quakes_commands_ptr`, `quakes_encode`, `quakes_mesh_count`, `quakes_mesh_indices_len`, `quakes_mesh_indices_ptr`, `quakes_mesh_item_version`, `quakes_mesh_surface_len`, `quakes_mesh_surface_ptr`, `quakes_mesh_version`, `quakes_mesh_vertices_len`, `quakes_mesh_vertices_ptr`, `quakes_texture_count`, `quakes_texture_height`, `quakes_texture_item_version`, `quakes_texture_pixels_len`, `quakes_texture_pixels_ptr`, `quakes_texture_srgb`, `quakes_texture_version`, `quakes_texture_width` |

### frame: `simbiguity_frame_wasm.wasm`, `engines/frame.js`

| Group | Exports |
|---|---|
| status | `frame_abi_version`, `frame_last_error_len`, `frame_last_error_ptr` |
| determinism | `frame_det_probe`, `frame_det_replay`, `frame_fingerprint` |
| drawing | `frame_apply`, `frame_commands_ptr`, `frame_encode`, `frame_free`, `frame_input_ptr`, `frame_new` |

### glaciers: `simbiguity_glaciers_wasm.wasm`, `engines/glaciers.js`

ABI version: **2** (raised after `v0.6.0` moved frame encoding to the shared `frame` wire encoder).

| Group | Exports |
|---|---|
| status | `glaciers_abi_version`, `glaciers_last_error_len`, `glaciers_last_error_ptr` |
| determinism | `glaciers_det_probe`, `glaciers_det_replay` |
| simulation | `glaciers_advance`, `glaciers_fingerprint`, `glaciers_free`, `glaciers_new`, `glaciers_orbit`, `glaciers_readouts`, `glaciers_set_climate`, `glaciers_set_hide_ice`, `glaciers_text_ptr`, `glaciers_zoom` |
| drawing | `glaciers_mesh_count`, `glaciers_mesh_indices_len`, `glaciers_mesh_indices_ptr`, `glaciers_mesh_surface_len`, `glaciers_mesh_surface_ptr`, `glaciers_mesh_version`, `glaciers_mesh_vertices_len`, `glaciers_mesh_vertices_ptr`, `glaciers_scene_wire`, `glaciers_texture_count`, `glaciers_texture_height`, `glaciers_texture_pixels_len`, `glaciers_texture_pixels_ptr`, `glaciers_texture_srgb`, `glaciers_texture_width`, `glaciers_wire_ptr` |

### aurora: `simbiguity_aurora_wasm.wasm`, `engines/aurora.js`

| Group | Exports |
|---|---|
| status | `aurora_abi_version`, `aurora_last_error_len`, `aurora_last_error_ptr` |
| determinism | `aurora_det_probe`, `aurora_det_replay` |
| simulation | `aurora_fingerprint`, `aurora_free`, `aurora_new`, `aurora_orbit`, `aurora_readouts`, `aurora_set_camera`, `aurora_set_params`, `aurora_step`, `aurora_text_ptr`, `aurora_trigger_substorm`, `aurora_zoom` |
| drawing | `aurora_commands_ptr`, `aurora_encode`, `aurora_mesh_count`, `aurora_mesh_indices_len`, `aurora_mesh_indices_ptr`, `aurora_mesh_surface_len`, `aurora_mesh_surface_ptr`, `aurora_mesh_version`, `aurora_mesh_version_at`, `aurora_mesh_vertices_len`, `aurora_mesh_vertices_ptr`, `aurora_texture_count`, `aurora_texture_height`, `aurora_texture_pixels_len`, `aurora_texture_pixels_ptr`, `aurora_texture_srgb`, `aurora_texture_version`, `aurora_texture_width` |

### avalanche: `simbiguity_avalanche_wasm.wasm`, `engines/avalanche.js`

| Group | Exports |
|---|---|
| status | `avalanche_abi_version`, `avalanche_last_error_len`, `avalanche_last_error_ptr` |
| determinism | `avalanche_det_probe`, `avalanche_det_replay` |
| simulation | `avalanche_click`, `avalanche_fingerprint`, `avalanche_free`, `avalanche_new`, `avalanche_new_custom`, `avalanche_new_warmed`, `avalanche_orbit`, `avalanche_place_berm`, `avalanche_readouts`, `avalanche_set_camera`, `avalanche_set_params`, `avalanche_step`, `avalanche_text_ptr`, `avalanche_trigger_slab`, `avalanche_zoom` |
| drawing | `avalanche_commands_ptr`, `avalanche_encode`, `avalanche_mesh_count`, `avalanche_mesh_indices_len`, `avalanche_mesh_indices_ptr`, `avalanche_mesh_surface_len`, `avalanche_mesh_surface_ptr`, `avalanche_mesh_version`, `avalanche_mesh_vertices_len`, `avalanche_mesh_vertices_ptr`, `avalanche_texture_count`, `avalanche_texture_height`, `avalanche_texture_pixels_len`, `avalanche_texture_pixels_ptr`, `avalanche_texture_srgb`, `avalanche_texture_version`, `avalanche_texture_width` |

### surf: `simbiguity_surf_wasm.wasm`, `engines/surf.js`

| Group | Exports |
|---|---|
| status | `surf_abi_version`, `surf_last_error_len`, `surf_last_error_ptr` |
| determinism | `surf_det_probe`, `surf_det_replay` |
| simulation | `surf_clear_dye`, `surf_drop_dye_at_pixel`, `surf_drop_dye_default`, `surf_fingerprint`, `surf_free`, `surf_new`, `surf_orbit`, `surf_readouts`, `surf_set_camera`, `surf_set_params`, `surf_step`, `surf_text_ptr`, `surf_zoom` |
| drawing | `surf_commands_ptr`, `surf_encode`, `surf_mesh_count`, `surf_mesh_indices_len`, `surf_mesh_indices_ptr`, `surf_mesh_surface_len`, `surf_mesh_surface_ptr`, `surf_mesh_version`, `surf_mesh_vertices_len`, `surf_mesh_vertices_ptr`, `surf_texture_count`, `surf_texture_height`, `surf_texture_pixels_len`, `surf_texture_pixels_ptr`, `surf_texture_srgb`, `surf_texture_version`, `surf_texture_width` |

### fireflies: `simbiguity_fireflies_wasm.wasm`, `engines/fireflies.js`

| Group | Exports |
|---|---|
| status | `fireflies_abi_version`, `fireflies_last_error_len`, `fireflies_last_error_ptr` |
| determinism | `fireflies_det_probe`, `fireflies_det_replay` |
| simulation | `fireflies_advance`, `fireflies_fingerprint`, `fireflies_free`, `fireflies_mean_frequency_hz`, `fireflies_moon_lux`, `fireflies_new`, `fireflies_orbit`, `fireflies_order_r`, `fireflies_pick_torch`, `fireflies_readouts`, `fireflies_set_controls`, `fireflies_set_eye_level`, `fireflies_set_night`, `fireflies_text_ptr`, `fireflies_torch_pulse`, `fireflies_zoom` |
| drawing | `fireflies_commands_len`, `fireflies_commands_ptr`, `fireflies_encode`, `fireflies_mesh_count`, `fireflies_mesh_indices_len`, `fireflies_mesh_indices_ptr`, `fireflies_mesh_surface_len`, `fireflies_mesh_surface_ptr`, `fireflies_mesh_version`, `fireflies_mesh_vertices_len`, `fireflies_mesh_vertices_ptr`, `fireflies_texture_count`, `fireflies_texture_height`, `fireflies_texture_pixels_len`, `fireflies_texture_pixels_ptr`, `fireflies_texture_srgb`, `fireflies_texture_width` |

### evolution: `simbiguity_evolution_wasm.wasm`, `engines/evolution.js`

| Group | Exports |
|---|---|
| status | `evolution_abi_version`, `evolution_last_error_len`, `evolution_last_error_ptr` |
| determinism | `evolution_det_probe`, `evolution_det_replay` |
| simulation | `evolution_advance`, `evolution_fingerprint`, `evolution_free`, `evolution_new`, `evolution_readouts`, `evolution_series_len`, `evolution_series_ptr`, `evolution_set_dominance`, `evolution_set_migration`, `evolution_set_population`, `evolution_set_predation`, `evolution_set_soot`, `evolution_set_year`, `evolution_step_cline_frequency`, `evolution_step_cline_width`, `evolution_text_ptr` |
| render & camera | `evolution_commands_ptr`, `evolution_encode`, `evolution_mesh_count`, `evolution_mesh_indices_len`, `evolution_mesh_indices_ptr`, `evolution_mesh_skin_len`, `evolution_mesh_skin_ptr`, `evolution_mesh_surface_len`, `evolution_mesh_surface_ptr`, `evolution_mesh_version`, `evolution_mesh_vertices_len`, `evolution_mesh_vertices_ptr`, `evolution_orbit`, `evolution_texture_count`, `evolution_texture_height`, `evolution_texture_pixels_len`, `evolution_texture_pixels_ptr`, `evolution_texture_srgb`, `evolution_texture_width`, `evolution_zoom` |

### ice: `simbiguity_ice_wasm.wasm`, `engines/ice.js`

| Group | Exports |
|---|---|
| status | `ice_abi_version`, `ice_last_error_len`, `ice_last_error_ptr` |
| determinism | `ice_det_probe`, `ice_det_replay` |
| simulation | `ice_advance`, `ice_fingerprint`, `ice_free`, `ice_new`, `ice_orbit`, `ice_profile_len`, `ice_profile_ptr`, `ice_readouts`, `ice_set_load`, `ice_set_salinity`, `ice_set_snow_depth`, `ice_set_thickness`, `ice_set_weather`, `ice_text_ptr`, `ice_zoom` |
| drawing | `ice_commands_ptr`, `ice_encode`, `ice_mesh_count`, `ice_mesh_indices_len`, `ice_mesh_indices_ptr`, `ice_mesh_skin_len`, `ice_mesh_skin_ptr`, `ice_mesh_surface_len`, `ice_mesh_surface_ptr`, `ice_mesh_version`, `ice_mesh_vertices_len`, `ice_mesh_vertices_ptr`, `ice_texture_count`, `ice_texture_height`, `ice_texture_pixels_len`, `ice_texture_pixels_ptr`, `ice_texture_srgb`, `ice_texture_version`, `ice_texture_width` |

### groundwater: `simbiguity_groundwater_wasm.wasm`, `engines/groundwater.js`

| Group | Exports |
|---|---|
| status | `groundwater_abi_version`, `groundwater_last_error_len`, `groundwater_last_error_ptr` |
| determinism | `groundwater_det_probe`, `groundwater_det_replay` |
| simulation | `groundwater_advance`, `groundwater_fingerprint`, `groundwater_free`, `groundwater_new`, `groundwater_orbit`, `groundwater_readouts`, `groundwater_section_len`, `groundwater_section_ptr`, `groundwater_set_pco2`, `groundwater_set_rain`, `groundwater_set_well`, `groundwater_text_ptr`, `groundwater_zoom` |
| drawing | `groundwater_commands_ptr`, `groundwater_encode`, `groundwater_mesh_count`, `groundwater_mesh_indices_len`, `groundwater_mesh_indices_ptr`, `groundwater_mesh_surface_len`, `groundwater_mesh_surface_ptr`, `groundwater_mesh_version`, `groundwater_mesh_vertices_len`, `groundwater_mesh_vertices_ptr`, `groundwater_texture_count`, `groundwater_texture_height`, `groundwater_texture_pixels_len`, `groundwater_texture_pixels_ptr`, `groundwater_texture_srgb`, `groundwater_texture_width` |

### films: `simbiguity_films_wasm.wasm`, `engines/films.js`

| Group | Exports |
|---|---|
| status | `films_abi_version`, `films_last_error_len`, `films_last_error_ptr` |
| simulation | `films_blow_fresh`, `films_fingerprint`, `films_free`, `films_new`, `films_orbit`, `films_pop`, `films_readouts`, `films_set_camera`, `films_set_evaporation`, `films_set_lens`, `films_set_ratio`, `films_step`, `films_text_ptr`, `films_zoom` |
| determinism | `films_det_probe`, `films_det_replay` |
| drawing | `films_commands_ptr`, `films_encode`, `films_mesh_count`, `films_mesh_indices_len`, `films_mesh_indices_ptr`, `films_mesh_surface_len`, `films_mesh_surface_ptr`, `films_mesh_version`, `films_mesh_vertices_len`, `films_mesh_vertices_ptr`, `films_texture_count`, `films_texture_height`, `films_texture_pixels_len`, `films_texture_pixels_ptr`, `films_texture_srgb`, `films_texture_version`, `films_texture_width` |

### orbits: `simbiguity_orbits_wasm.wasm`, `engines/orbits.js`

| Group | Exports |
|---|---|
| status | `orbits_abi_version`, `orbits_last_error_len`, `orbits_last_error_ptr` |
| determinism | `orbits_det_probe`, `orbits_det_replay` |
| lifecycle & simulation | `orbits_add_trojans`, `orbits_fingerprint`, `orbits_free`, `orbits_launch_hohmann`, `orbits_new`, `orbits_readouts`, `orbits_readouts_ptr`, `orbits_set_integrator`, `orbits_set_kozai_inclination`, `orbits_set_scale_mode`, `orbits_set_time_rate`, `orbits_step` |
| camera | `orbits_orbit`, `orbits_set_camera`, `orbits_zoom` |
| 3D meshes & textures | `orbits_commands_ptr`, `orbits_frame`, `orbits_mesh_count`, `orbits_mesh_indices_len`, `orbits_mesh_indices_ptr`, `orbits_mesh_surface_len`, `orbits_mesh_surface_ptr`, `orbits_mesh_version`, `orbits_mesh_vertices_len`, `orbits_mesh_vertices_ptr`, `orbits_texture_count`, `orbits_texture_height`, `orbits_texture_pixels_len`, `orbits_texture_pixels_ptr`, `orbits_texture_srgb`, `orbits_texture_width` |

### hurricanes: `simbiguity_hurricanes_wasm.wasm`, `engines/hurricanes.js`

| Group | Exports |
|---|---|
| status | `hurricanes_abi_version`, `hurricanes_last_error_len`, `hurricanes_last_error_ptr` |
| determinism | `hurricanes_det_probe`, `hurricanes_det_replay` |
| simulation | `hurricanes_fingerprint`, `hurricanes_free`, `hurricanes_landfall`, `hurricanes_new`, `hurricanes_preset`, `hurricanes_readouts`, `hurricanes_set_camera_mode`, `hurricanes_set_latitude`, `hurricanes_set_outflow`, `hurricanes_set_sst`, `hurricanes_set_track`, `hurricanes_step`, `hurricanes_text_ptr` |
| drawing & camera | `hurricanes_cloud_volume_len`, `hurricanes_cloud_volume_ptr`, `hurricanes_cloud_volume_size`, `hurricanes_commands_ptr`, `hurricanes_encode`, `hurricanes_mesh_count`, `hurricanes_mesh_indices_len`, `hurricanes_mesh_indices_ptr`, `hurricanes_mesh_surface_len`, `hurricanes_mesh_surface_ptr`, `hurricanes_mesh_version`, `hurricanes_mesh_vertices_len`, `hurricanes_mesh_vertices_ptr`, `hurricanes_orbit`, `hurricanes_texture_count`, `hurricanes_texture_height`, `hurricanes_texture_pixels_len`, `hurricanes_texture_pixels_ptr`, `hurricanes_texture_srgb`, `hurricanes_texture_version`, `hurricanes_texture_width`, `hurricanes_zoom` |

### materials: `simbiguity_materials_wasm.wasm`, `engines/materials.js`

Each query writes a JSON answer into the shared text buffer and returns its
length in bytes (negative on error).

| Group | Exports |
|---|---|
| status | `materials_abi_version`, `materials_last_error_len`, `materials_last_error_ptr` |
| determinism | `materials_det_probe`, `materials_det_replay`, `materials_fingerprint` |
| catalog | `materials_count`, `materials_entry`, `materials_entry_sources`, `materials_friction`, `materials_list`, `materials_sources`, `materials_surface`, `materials_text_ptr` |
