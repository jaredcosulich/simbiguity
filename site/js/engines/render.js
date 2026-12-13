// render.js — the browser API for simbiguity's rendering showcase bridge.
//
//   import { loadRender } from "./engines/render.js";
//   const render = await loadRender("./simbiguity_render_wasm.wasm");
//   const sun = new render.Sun();          // one scene, living inside WASM
//
// The bridge (crates/simbiguity-render-wasm) hosts the renderer's scenes:
// air, camera, gallery, indirect, materials, model, shadows, sun and weather. Each
// builds a draw-command buffer in Rust; `WebGL2Executor` (../webgl2-executor.js)
// replays it. The per-scene classes live in ../<scene>-bridge.js; this module
// loads and checks the bridge and hands them out together.

import { airClass } from "../air-bridge.js";
import { cameraClass } from "../camera-bridge.js";
import { flagshipClass } from "../flagship-bridge.js";
import { galleryClass } from "../gallery-bridge.js";
import { indirectClass } from "../indirect-bridge.js";
import { landscapeClass } from "../landscape-bridge.js";
import { modelClass } from "../model-bridge.js";
import { shadowsClass } from "../shadows-bridge.js";
import { viewClasses } from "../simbiguity-render.js";
import { sunClass } from "../sun-bridge.js";
import { weatherClass } from "../weather-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "render";

/** The browser API version this module speaks (`render_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_render_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "render_abi_version", "render_air_advance", "render_air_commands_ptr", "render_air_encode",
  "render_air_free", "render_air_mesh_count", "render_air_mesh_indices_len",
  "render_air_mesh_indices_ptr", "render_air_mesh_vertices_len", "render_air_mesh_vertices_ptr",
  "render_air_new", "render_air_orbit", "render_air_readouts", "render_air_readouts_ptr",
  "render_air_zoom", "render_camera_commands_ptr", "render_camera_encode", "render_camera_focus_m",
  "render_camera_free", "render_camera_mesh_count", "render_camera_mesh_indices_len",
  "render_camera_mesh_indices_ptr", "render_camera_mesh_vertices_len", "render_camera_mesh_vertices_ptr",
  "render_camera_new", "render_camera_orbit", "render_camera_readouts", "render_camera_readouts_ptr",
  "render_camera_set_lens", "render_camera_step", "render_camera_zoom",
  "render_flagship_commands_ptr", "render_flagship_encode", "render_flagship_free",
  "render_flagship_look", "render_flagship_mesh_count", "render_flagship_mesh_indices_len",
  "render_flagship_mesh_indices_ptr", "render_flagship_mesh_surface_len",
  "render_flagship_mesh_surface_ptr", "render_flagship_mesh_vertices_len",
  "render_flagship_mesh_vertices_ptr", "render_flagship_new", "render_flagship_new_baked",
  "render_flagship_readouts",
  "render_flagship_readouts_ptr", "render_flagship_report_frame_ms", "render_flagship_reset",
  "render_flagship_set_mode", "render_flagship_set_preset", "render_flagship_set_seed",
  "render_flagship_step", "render_flagship_step_exposure", "render_flagship_texture_count", "render_flagship_texture_height",
  "render_flagship_texture_pixels_len", "render_flagship_texture_pixels_ptr",
  "render_flagship_texture_srgb", "render_flagship_texture_width",
  "render_gallery_commands_ptr",
  "render_gallery_encode",
  "render_gallery_free", "render_gallery_mesh_count", "render_gallery_mesh_indices_len",
  "render_gallery_mesh_indices_ptr", "render_gallery_mesh_surface_len",
  "render_gallery_mesh_surface_ptr", "render_gallery_mesh_vertices_len",
  "render_gallery_mesh_vertices_ptr", "render_gallery_new", "render_gallery_new_weathered",
  "render_gallery_orbit",
  "render_gallery_readouts", "render_gallery_readouts_ptr", "render_gallery_set_time",
  "render_gallery_texture_count", "render_gallery_texture_height",
  "render_gallery_texture_pixels_len", "render_gallery_texture_pixels_ptr",
  "render_gallery_texture_srgb", "render_gallery_texture_width", "render_gallery_zoom",
  "render_indirect_advance", "render_indirect_commands_ptr", "render_indirect_encode",
  "render_indirect_free", "render_indirect_mesh_count", "render_indirect_mesh_indices_len",
  "render_indirect_mesh_indices_ptr", "render_indirect_mesh_vertices_len",
  "render_indirect_mesh_vertices_ptr", "render_indirect_new", "render_indirect_orbit",
  "render_indirect_readouts", "render_indirect_readouts_ptr", "render_indirect_set_flags",
  "render_indirect_set_light", "render_indirect_zoom",
  "render_landscape_commands_ptr", "render_landscape_encode", "render_landscape_free",
  "render_landscape_look", "render_landscape_mesh_count", "render_landscape_mesh_indices_len",
  "render_landscape_mesh_indices_ptr", "render_landscape_mesh_surface_len",
  "render_landscape_mesh_surface_ptr", "render_landscape_mesh_vertices_len",
  "render_landscape_mesh_vertices_ptr", "render_landscape_new", "render_landscape_readouts",
  "render_landscape_readouts_ptr", "render_landscape_reset", "render_landscape_set_debug_rings",
  "render_landscape_set_sky", "render_landscape_set_view", "render_landscape_set_world",
  "render_landscape_step", "render_landscape_texture_count", "render_landscape_texture_height",
  "render_landscape_texture_pixels_len", "render_landscape_texture_pixels_ptr",
  "render_landscape_texture_srgb", "render_landscape_texture_width",
  "render_last_error_len", "render_last_error_ptr", "render_materials_check_lights",
  "render_materials_commands_ptr", "render_materials_encode", "render_materials_free",
  "render_materials_mesh_count", "render_materials_mesh_indices_len",
  "render_materials_mesh_indices_ptr", "render_materials_mesh_surface_len",
  "render_materials_mesh_surface_ptr", "render_materials_mesh_vertices_len",
  "render_materials_mesh_vertices_ptr", "render_materials_new", "render_materials_orbit",
  "render_materials_readouts", "render_materials_readouts_ptr", "render_materials_set_glass",
  "render_materials_set_metal_film",
  "render_materials_texture_count", "render_materials_texture_height",
  "render_materials_texture_pixels_len", "render_materials_texture_pixels_ptr",
  "render_materials_texture_srgb", "render_materials_texture_width",
  "render_materials_trace_camera", "render_materials_trace_camera_ptr",
  "render_materials_trace_scene_pack", "render_materials_trace_scene_pack_len",
  "render_materials_trace_scene_pack_ptr", "render_materials_zoom",
  "render_mem_alloc", "render_mem_free", "render_model_commands_ptr", "render_model_encode",
  "render_model_free", "render_model_mesh_count", "render_model_mesh_indices_len",
  "render_model_mesh_indices_ptr", "render_model_mesh_surface_len",
  "render_model_mesh_surface_ptr", "render_model_mesh_vertices_len",
  "render_model_mesh_vertices_ptr", "render_model_new", "render_model_orbit",
  "render_model_readouts", "render_model_readouts_ptr", "render_model_texture_count",
  "render_model_texture_height", "render_model_texture_pixels_len",
  "render_model_texture_pixels_ptr", "render_model_texture_srgb", "render_model_texture_width",
  "render_model_zoom",
  "render_night_advance", "render_night_commands_ptr", "render_night_encode", "render_night_free",
  "render_night_mesh_count", "render_night_mesh_indices_len", "render_night_mesh_indices_ptr",
  "render_night_mesh_vertices_len", "render_night_mesh_vertices_ptr", "render_night_new",
  "render_night_orbit", "render_night_readouts", "render_night_readouts_ptr", "render_night_zoom",
  "render_obscura_commands_ptr", "render_obscura_encode", "render_obscura_free",
  "render_obscura_mesh_count", "render_obscura_mesh_indices_len",
  "render_obscura_mesh_indices_ptr", "render_obscura_mesh_vertices_len",
  "render_obscura_mesh_vertices_ptr", "render_obscura_new", "render_obscura_orbit",
  "render_obscura_readouts", "render_obscura_readouts_ptr", "render_obscura_texture_count",
  "render_obscura_texture_height", "render_obscura_texture_pixels_len",
  "render_obscura_texture_pixels_ptr", "render_obscura_texture_srgb",
  "render_obscura_texture_width", "render_obscura_zoom",
  "render_photo_begin", "render_photo_pixels_len", "render_photo_pixels_ptr",
  "render_photo_progress", "render_photo_scene", "render_photo_step",
  "render_shadows_commands_ptr", "render_shadows_encode", "render_shadows_free",
  "render_shadows_mesh_count", "render_shadows_mesh_indices_len",
  "render_shadows_mesh_indices_ptr", "render_shadows_mesh_vertices_len",
  "render_shadows_mesh_vertices_ptr", "render_shadows_new", "render_shadows_orbit",
  "render_shadows_readouts", "render_shadows_readouts_ptr", "render_shadows_zoom",
  "render_sun_commands_ptr", "render_sun_encode", "render_sun_free", "render_sun_mesh_count",
  "render_sun_mesh_indices_len", "render_sun_mesh_indices_ptr", "render_sun_mesh_vertices_len",
  "render_sun_mesh_vertices_ptr", "render_sun_new", "render_sun_orbit", "render_sun_readouts",
  "render_sun_readouts_ptr", "render_sun_set", "render_sun_zoom",
  "render_weather_cloud_info", "render_weather_cloud_info_ptr", "render_weather_cloud_volume_len",
  "render_weather_cloud_volume_ptr", "render_weather_cloud_volume_size",
  "render_weather_commands_ptr", "render_weather_encode", "render_weather_free",
  "render_weather_mesh_count", "render_weather_mesh_indices_len", "render_weather_mesh_indices_ptr",
  "render_weather_mesh_vertices_len", "render_weather_mesh_vertices_ptr", "render_weather_new",
  "render_weather_orbit", "render_weather_readouts", "render_weather_readouts_ptr",
  "render_weather_set", "render_weather_set_altitude", "render_weather_set_view",
  "render_weather_tick", "render_weather_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the render bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadRender(source) {
  return renderApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function renderFromExports(exports) {
  return renderApi(bridgeFromExports(exports, SPEC));
}

function renderApi(bridge) {
  const w = bridge.exports;
  const { check } = bridge;
  return {
    bridge,
    Air: airClass(w, check),
    Camera: cameraClass(w, check),
    Flagship: flagshipClass(w, check),
    Gallery: galleryClass(w, check),
    Indirect: indirectClass(w, check),
    Landscape: landscapeClass(w, check),
    Materials: viewClasses(w).Materials,
    Model: modelClass(w, check),
    Shadows: shadowsClass(w, check),
    Sun: sunClass(w, check),
    Weather: weatherClass(w, check),
  };
}
