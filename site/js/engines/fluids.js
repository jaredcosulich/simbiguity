// fluids.js — the browser API for simbiguity's fluids engine bridge.
//
//   const { fluids } = await loadFluids("./simbiguity_fluids_wasm.wasm");
//
// (loadFluids is exported below; site/demos/fluids/demo.js imports it.)
//
// The `Fluids` class (smoke rooms and the stir tank) lives in
// ../simbiguity-fluids.js; this module loads and checks the bridge
// (crates/simbiguity-fluids-wasm) and hands it out.

import { Fluids } from "../simbiguity-fluids.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "fluids";

/** The browser API version this module speaks (`fluids_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_fluids_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "fluids_abi_version", "fluids_advance", "fluids_dt", "fluids_free", "fluids_image_height",
  "fluids_image_ptr", "fluids_image_width", "fluids_last_error_len", "fluids_last_error_ptr",
  "fluids_last_iterations", "fluids_mesh_count", "fluids_mesh_indices_len",
  "fluids_mesh_indices_ptr", "fluids_mesh_vertices_len", "fluids_mesh_vertices_ptr",
  "fluids_pool_drop", "fluids_pool_new", "fluids_pool_new_scaled", "fluids_pool_render",
  "fluids_pool_set_debug", "fluids_readouts", "fluids_readouts_ptr", "fluids_room_commands_ptr",
  "fluids_room_encode", "fluids_room_new", "fluids_room_new_scaled", "fluids_room_orbit",
  "fluids_room_volume", "fluids_room_volume_dim", "fluids_room_volume_ptr", "fluids_room_zoom",
  "fluids_tank_new", "fluids_tank_new_scaled", "fluids_tank_render", "fluids_tank_stir",
  "fluids_tank_swirl",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the fluids bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadFluids(source) {
  return fluidsApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function fluidsFromExports(exports) {
  return fluidsApi(bridgeFromExports(exports, SPEC));
}

function fluidsApi(bridge) {
  return { bridge, fluids: new Fluids(bridge.exports) };
}
