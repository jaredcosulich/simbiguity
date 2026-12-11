// house.js — the browser API for simbiguity's walk-through house bridge.
//
//   import { loadHouse } from "./engines/house.js";
//   const { House } = await loadHouse("./simbiguity_house_wasm.wasm");
//
// The `House` class itself lives in ../house-bridge.js; this module loads and
// checks the bridge (crates/simbiguity-house-wasm) and hands it out.

import { houseClass } from "../house-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "house";

/** The browser API version this module speaks (`house_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_house_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "house_abi_version", "house_commands_ptr", "house_door_count", "house_encode", "house_focus_m",
  "house_free", "house_last_error_len", "house_last_error_ptr", "house_look", "house_mesh_count",
  "house_mesh_indices_len", "house_mesh_indices_ptr", "house_mesh_surface_len",
  "house_mesh_surface_ptr", "house_mesh_vertices_len", "house_mesh_vertices_ptr", "house_new",
  "house_pose", "house_readouts", "house_readouts_ptr", "house_set_autofocus", "house_set_door",
  "house_set_head_bob", "house_set_pose", "house_set_view", "house_step_exposure", "house_texture_count",
  "house_texture_height", "house_texture_pixels_len", "house_texture_pixels_ptr",
  "house_texture_srgb", "house_texture_width", "house_walk",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the house bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadHouse(source) {
  return houseApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function houseFromExports(exports) {
  return houseApi(bridgeFromExports(exports, SPEC));
}

function houseApi(bridge) {
  return { bridge, House: houseClass(bridge.exports, bridge.check) };
}
