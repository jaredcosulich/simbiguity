// walk.js — the browser API for simbiguity's walkable-room bridge.
//
//   import { loadWalk } from "./engines/walk.js";
//   const { Walk } = await loadWalk("./simbiguity_walk_wasm.wasm");
//
// The `Walk` class itself lives in ../walk-bridge.js; this module loads and
// checks the bridge (crates/simbiguity-walk-wasm) and hands it out.

import { walkClass } from "../walk-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "walk";

/** The browser API version this module speaks (`walk_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_walk_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "walk_abi_version", "walk_advance", "walk_commands_ptr", "walk_encode", "walk_free",
  "walk_last_error_len", "walk_last_error_ptr", "walk_look", "walk_mesh_count",
  "walk_mesh_indices_len", "walk_mesh_indices_ptr", "walk_mesh_surface_len",
  "walk_mesh_surface_ptr", "walk_mesh_vertices_len", "walk_mesh_vertices_ptr", "walk_new",
  "walk_push", "walk_readouts", "walk_readouts_ptr", "walk_reset_props", "walk_set_input",
  "walk_set_pose", "walk_set_ramp_wetness", "walk_step_exposure", "walk_target_label_len", "walk_target_label_ptr",
  "walk_texture_count", "walk_texture_height", "walk_texture_pixels_len",
  "walk_texture_pixels_ptr", "walk_texture_srgb", "walk_texture_width",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the walk bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadWalk(source) {
  return walkApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function walkFromExports(exports) {
  return walkApi(bridgeFromExports(exports, SPEC));
}

function walkApi(bridge) {
  return { bridge, Walk: walkClass(bridge.exports, bridge.check, new TextDecoder()) };
}
