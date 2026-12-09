// waves.js — the browser API for simbiguity's waves engine bridge.
//
//   const { waves } = await loadWaves("./simbiguity_waves_wasm.wasm");
//
// The `Waves` class (strings, pipes and the ripple tank) lives in
// ../simbiguity-waves.js; this module loads and checks the bridge
// (crates/simbiguity-waves-wasm) and hands it out.

import { Waves } from "../simbiguity-waves.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "waves";

/** The browser API version this module speaks (`waves_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_waves_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "waves_abi_version", "waves_advance", "waves_audio_ptr", "waves_excite", "waves_free",
  "waves_image_height", "waves_image_ptr", "waves_image_width", "waves_last_error_len",
  "waves_last_error_ptr", "waves_measured_fundamental", "waves_ocean_atlas_height",
  "waves_ocean_atlas_ptr", "waves_ocean_atlas_tex_id", "waves_ocean_atlas_width",
  "waves_ocean_buoy_height", "waves_ocean_buoy_tilt_deg", "waves_ocean_cmd_ptr",
  "waves_ocean_detail_size", "waves_ocean_dominant_wavelength", "waves_ocean_encode",
  "waves_ocean_foam_coverage", "waves_ocean_free", "waves_ocean_height_at",
  "waves_ocean_mesh_count", "waves_ocean_mesh_indices_len", "waves_ocean_mesh_indices_ptr",
  "waves_ocean_mesh_vertices_len", "waves_ocean_mesh_vertices_ptr", "waves_ocean_new",
  "waves_ocean_normal_map_ptr", "waves_ocean_normal_tex_id", "waves_ocean_phase_speed",
  "waves_ocean_roughness_map_ptr", "waves_ocean_roughness_tex_id", "waves_ocean_set_camera",
  "waves_ocean_set_params", "waves_ocean_set_weather_wind", "waves_ocean_significant_height",
  "waves_ocean_step", "waves_ocean_velocity_y_at", "waves_ocean_wind_speed", "waves_pipe_new",
  "waves_record", "waves_render_line", "waves_render_spectrum", "waves_render_tank",
  "waves_resonance", "waves_sample_rate", "waves_spectrum", "waves_string_new",
  "waves_tank_advance", "waves_tank_double_slit", "waves_tank_measured_spacing",
  "waves_tank_predicted_spacing", "waves_tank_reset_intensity", "waves_tank_settle_time",
  "waves_tank_time",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the waves bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadWaves(source) {
  return wavesApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function wavesFromExports(exports) {
  return wavesApi(bridgeFromExports(exports, SPEC));
}

function wavesApi(bridge) {
  return { bridge, waves: new Waves(bridge.exports) };
}
