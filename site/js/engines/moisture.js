// moisture.js — the browser API for simbiguity's moisture transport bridge.
//
//   const moisture = await loadMoisture("./simbiguity_moisture_wasm.wasm");
//   const scene = moisture.scene("cloth"); // paper, cloth, glass, plaster

import { LIQUIDS, MoistureScene, SCENES } from "../moisture-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "moisture";

/** The browser API version this module speaks (`moisture_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_moisture_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "moisture_abi_version",
  "moisture_advance",
  "moisture_commands_ptr",
  "moisture_drip",
  "moisture_drip_screen",
  "moisture_encode",
  "moisture_free",
  "moisture_last_error_len",
  "moisture_last_error_ptr",
  "moisture_mesh_count",
  "moisture_mesh_indices_len",
  "moisture_mesh_indices_ptr",
  "moisture_mesh_surface_len",
  "moisture_mesh_surface_ptr",
  "moisture_mesh_vertices_len",
  "moisture_mesh_vertices_ptr",
  "moisture_new",
  "moisture_orbit",
  "moisture_readouts",
  "moisture_set_air",
  "moisture_text_ptr",
  "moisture_texture_count",
  "moisture_texture_height",
  "moisture_texture_pixels_len",
  "moisture_texture_pixels_ptr",
  "moisture_texture_srgb",
  "moisture_texture_width",
  "moisture_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the moisture bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadMoisture(source) {
  return moistureApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function moistureFromExports(exports) {
  return moistureApi(bridgeFromExports(exports, SPEC));
}

function moistureApi(bridge) {
  return {
    bridge,
    SCENES,
    LIQUIDS,
    /** Builds a scene by slug ("paper", "cloth", "glass", "plaster") or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.paper);
      return new MoistureScene(bridge.exports, code);
    },
  };
}
