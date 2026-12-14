// lava.js — the browser API for simbiguity's 3D cooling Bingham lava bridge.
//
//   const lava = await loadLava("./simbiguity_lava_wasm.wasm");
//   const scene = lava.scene("channel"); // channel, stall, compare

import { LAVA_KINDS, LavaScene, SCENES } from "../lava-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "lava";

/** The browser API version this module speaks (`lava_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_lava_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "lava_abi_version",
  "lava_advance",
  "lava_commands_ptr",
  "lava_encode",
  "lava_fingerprint",
  "lava_free",
  "lava_last_error_len",
  "lava_last_error_ptr",
  "lava_mesh_count",
  "lava_mesh_indices_len",
  "lava_mesh_indices_ptr",
  "lava_mesh_surface_len",
  "lava_mesh_surface_ptr",
  "lava_mesh_version",
  "lava_mesh_vertices_len",
  "lava_mesh_vertices_ptr",
  "lava_new",
  "lava_orbit",
  "lava_readouts",
  "lava_set_kind",
  "lava_set_vent",
  "lava_text_ptr",
  "lava_texture_count",
  "lava_texture_height",
  "lava_texture_pixels_len",
  "lava_texture_pixels_ptr",
  "lava_texture_srgb",
  "lava_texture_width",
  "lava_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the lava bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadLava(source) {
  return lavaApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function lavaFromExports(exports) {
  return lavaApi(bridgeFromExports(exports, SPEC));
}

function lavaApi(bridge) {
  return {
    bridge,
    SCENES,
    LAVA_KINDS,
    /** Builds a volcanic lava flow scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.channel);
      return new LavaScene(bridge.exports, code);
    },
  };
}
