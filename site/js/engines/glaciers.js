// glaciers.js — the browser API for simbiguity's 3D shallow-ice glacier bridge.
//
//   const glaciers = await loadGlaciers("./simbiguity_glaciers_wasm.wasm");
//   const scene = glaciers.scene("grow"); // grow, retreat, carve

import { GlacierScene, SCENES } from "../glaciers-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "glaciers";

/** The browser API version this module speaks (`glaciers_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_glaciers_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "glaciers_abi_version",
  "glaciers_advance",
  "glaciers_commands_ptr",
  "glaciers_encode",
  "glaciers_fingerprint",
  "glaciers_free",
  "glaciers_last_error_len",
  "glaciers_last_error_ptr",
  "glaciers_mesh_count",
  "glaciers_mesh_indices_len",
  "glaciers_mesh_indices_ptr",
  "glaciers_mesh_surface_len",
  "glaciers_mesh_surface_ptr",
  "glaciers_mesh_version",
  "glaciers_mesh_vertices_len",
  "glaciers_mesh_vertices_ptr",
  "glaciers_new",
  "glaciers_orbit",
  "glaciers_readouts",
  "glaciers_set_climate",
  "glaciers_set_hide_ice",
  "glaciers_text_ptr",
  "glaciers_texture_count",
  "glaciers_texture_height",
  "glaciers_texture_pixels_len",
  "glaciers_texture_pixels_ptr",
  "glaciers_texture_srgb",
  "glaciers_texture_width",
  "glaciers_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the glaciers bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadGlaciers(source) {
  return glaciersApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function glaciersFromExports(exports) {
  return glaciersApi(bridgeFromExports(exports, SPEC));
}

function glaciersApi(bridge) {
  return {
    bridge,
    SCENES,
    /** Builds an alpine glacier scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.grow);
      return new GlacierScene(bridge.exports, code);
    },
  };
}
