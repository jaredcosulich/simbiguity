// wind.js — the browser API for simbiguity's 3D wind field bridge.
//
//   const wind = await loadWind("./simbiguity_wind_wasm.wasm");
//   const scene = wind.scene("ridge"); // calm, gusty, ridge, forest

import { SCENES, WindScene } from "../wind-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "wind";

/** The browser API version this module speaks (`wind_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_wind_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "wind_abi_version",
  "wind_advance",
  "wind_commands_ptr",
  "wind_encode",
  "wind_fingerprint",
  "wind_free",
  "wind_last_error_len",
  "wind_last_error_ptr",
  "wind_mesh_count",
  "wind_mesh_indices_len",
  "wind_mesh_indices_ptr",
  "wind_mesh_surface_len",
  "wind_mesh_surface_ptr",
  "wind_mesh_version",
  "wind_mesh_vertices_len",
  "wind_mesh_vertices_ptr",
  "wind_new",
  "wind_orbit",
  "wind_pack_field_texture",
  "wind_packed_field_ptr",
  "wind_readouts",
  "wind_set_roughness",
  "wind_set_wind",
  "wind_text_ptr",
  "wind_texture_count",
  "wind_texture_height",
  "wind_texture_pixels_len",
  "wind_texture_pixels_ptr",
  "wind_texture_srgb",
  "wind_texture_width",
  "wind_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the wind bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadWind(source) {
  return windApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function windFromExports(exports) {
  return windApi(bridgeFromExports(exports, SPEC));
}

function windApi(bridge) {
  return {
    bridge,
    SCENES,
    /** Builds a wind landscape scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.ridge);
      return new WindScene(bridge.exports, code);
    },
  };
}
