// flocks.js — the browser API for simbiguity's collective-motion bridge.
//
//   const flocks = await loadFlocks("./simbiguity_flocks_wasm.wasm");
//   const scene = flocks.scene("murmuration"); // murmuration, sardines, vicsek, single

import { FlockScene, SCENES } from "../flocks-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "flocks";

/** The browser API version this module speaks (`flocks_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_flocks_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "flocks_abi_version",
  "flocks_chart_commands_len",
  "flocks_chart_commands_ptr",
  "flocks_chart_draw",
  "flocks_chart_labels_len",
  "flocks_chart_labels_ptr",
  "flocks_chart_mesh_count",
  "flocks_chart_mesh_indices_len",
  "flocks_chart_mesh_indices_ptr",
  "flocks_chart_mesh_vertices_len",
  "flocks_chart_mesh_vertices_ptr",
  "flocks_commands_ptr",
  "flocks_encode",
  "flocks_free",
  "flocks_last_error_len",
  "flocks_last_error_ptr",
  "flocks_mesh_count",
  "flocks_mesh_indices_len",
  "flocks_mesh_indices_ptr",
  "flocks_mesh_vertices_len",
  "flocks_mesh_vertices_ptr",
  "flocks_new",
  "flocks_orbit",
  "flocks_order_parameter",
  "flocks_readouts",
  "flocks_set_noise",
  "flocks_set_predator_active",
  "flocks_set_predator_pursue",
  "flocks_set_wind",
  "flocks_steer_predator",
  "flocks_steer_predator_screen",
  "flocks_step",
  "flocks_text_ptr",
  "flocks_transforms_len",
  "flocks_transforms_ptr",
  "flocks_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the flocks bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadFlocks(source) {
  return flocksApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function flocksFromExports(exports) {
  return flocksApi(bridgeFromExports(exports, SPEC));
}

function flocksApi(bridge) {
  return {
    bridge,
    SCENES,
    /** Builds a scene by slug ("murmuration", "sardines", "vicsek", "single") or numeric code. */
    scene: (which, { count = 0, seed = 42 } = {}) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.murmuration);
      return new FlockScene(bridge.exports, code, count, seed);
    },
  };
}
