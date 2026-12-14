// aeolian.js — the browser API for simbiguity's 3D aeolian sand & snow bridge.
//
//   const aeolian = await loadAeolian("./simbiguity_aeolian_wasm.wasm");
//   const scene = aeolian.scene("barchans"); // barchans, threshold, snowfence, reversal

import { AeolianScene, MATERIALS, SCENES } from "../aeolian-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "aeolian";

/** The browser API version this module speaks (`aeolian_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_aeolian_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "aeolian_abi_version",
  "aeolian_advance",
  "aeolian_commands_ptr",
  "aeolian_encode",
  "aeolian_fingerprint",
  "aeolian_flip_wind",
  "aeolian_free",
  "aeolian_last_error_len",
  "aeolian_last_error_ptr",
  "aeolian_mesh_count",
  "aeolian_mesh_indices_len",
  "aeolian_mesh_indices_ptr",
  "aeolian_mesh_surface_len",
  "aeolian_mesh_surface_ptr",
  "aeolian_mesh_version",
  "aeolian_mesh_vertices_len",
  "aeolian_mesh_vertices_ptr",
  "aeolian_new",
  "aeolian_orbit",
  "aeolian_readouts",
  "aeolian_set_material",
  "aeolian_set_wind",
  "aeolian_text_ptr",
  "aeolian_texture_count",
  "aeolian_texture_height",
  "aeolian_texture_pixels_len",
  "aeolian_texture_pixels_ptr",
  "aeolian_texture_srgb",
  "aeolian_texture_width",
  "aeolian_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the aeolian bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadAeolian(source) {
  return aeolianApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function aeolianFromExports(exports) {
  return aeolianApi(bridgeFromExports(exports, SPEC));
}

function aeolianApi(bridge) {
  return {
    bridge,
    SCENES,
    MATERIALS,
    /** Builds an aeolian dunes scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.barchans);
      return new AeolianScene(bridge.exports, code);
    },
  };
}
