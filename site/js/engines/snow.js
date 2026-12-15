// snow.js — the browser API for simbiguity's snow & lake-ice bridge.
//
//   const snow = await loadSnow("./simbiguity_snow_wasm.wasm");
//   const scene = snow.scene("overnight"); // overnight, thaw, pond, steep, warm

import { CRYSTAL_MODELS, SCENES, SnowCrystal, SnowScene } from "../snow-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "snow";

/** The browser API version this module speaks (`snow_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_snow_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "snow_abi_version",
  "snow_advance",
  "snow_commands_ptr",
  "snow_crystal_clear_path",
  "snow_crystal_fingerprint",
  "snow_crystal_free",
  "snow_crystal_new",
  "snow_crystal_pixels_ptr",
  "snow_crystal_push_layer",
  "snow_crystal_readouts",
  "snow_crystal_render",
  "snow_crystal_reset",
  "snow_crystal_run_path",
  "snow_crystal_set_conditions",
  "snow_crystal_step",
  "snow_crystal_text_ptr",
  "snow_encode",
  "snow_fingerprint",
  "snow_free",
  "snow_last_error_len",
  "snow_last_error_ptr",
  "snow_mesh_count",
  "snow_mesh_indices_len",
  "snow_mesh_indices_ptr",
  "snow_mesh_surface_len",
  "snow_mesh_surface_ptr",
  "snow_mesh_vertices_len",
  "snow_mesh_vertices_ptr",
  "snow_new",
  "snow_orbit",
  "snow_readouts",
  "snow_set_precip",
  "snow_set_temp",
  "snow_text_ptr",
  "snow_texture_count",
  "snow_texture_height",
  "snow_texture_pixels_len",
  "snow_texture_pixels_ptr",
  "snow_texture_srgb",
  "snow_texture_width",
  "snow_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the snow bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadSnow(source) {
  return snowApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function snowFromExports(exports) {
  return snowApi(bridgeFromExports(exports, SPEC));
}

function snowApi(bridge) {
  return {
    bridge,
    SCENES,
    CRYSTAL_MODELS,
    /** Builds a winter garden scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.overnight);
      return new SnowScene(bridge.exports, code);
    },
    /** Builds a hexagonal snow-crystal simulator handle. */
    crystal: (opts) => new SnowCrystal(bridge.exports, opts),
  };
}
