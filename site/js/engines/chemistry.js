// chemistry.js — the browser API for simbiguity's reaction-rate engine bridge.
//
//   import { loadChemistry } from "./engines/chemistry.js";
//   const chemistry = await loadChemistry("./simbiguity_chemistry_wasm.wasm");
//   const scene = chemistry.scene(0);   // 0 letter, 1 painting, 2 radium
//   const flame = chemistry.flame(1);   // 0 candle evening, 1 by a door, 2 oil lamp
//
// `ChemistryScene` and `FlameScene` live in ../chemistry-bridge.js; this
// module loads and checks the bridge (crates/simbiguity-chemistry-wasm) and
// hands them out.

import { ChemistryScene, FlameScene } from "../chemistry-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "chemistry";

/** The browser API version this module speaks (`chemistry_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_chemistry_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "chemistry_abi_version", "chemistry_advance", "chemistry_commands_len", "chemistry_commands_ptr",
  "chemistry_draw", "chemistry_flame_new", "chemistry_free", "chemistry_labels_len",
  "chemistry_labels_ptr", "chemistry_last_error_len", "chemistry_last_error_ptr",
  "chemistry_mesh_count", "chemistry_mesh_indices_len", "chemistry_mesh_indices_ptr",
  "chemistry_mesh_vertices_len", "chemistry_mesh_vertices_ptr", "chemistry_new",
  "chemistry_readouts", "chemistry_set_door", "chemistry_set_lamp", "chemistry_set_wick",
  "chemistry_text_ptr",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the chemistry bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadChemistry(source) {
  return chemistryApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function chemistryFromExports(exports) {
  return chemistryApi(bridgeFromExports(exports, SPEC));
}

function chemistryApi(bridge) {
  return {
    bridge,
    /** Builds scene number `code` (see crates/simbiguity-chemistry-wasm). */
    scene: (code) => new ChemistryScene(bridge.exports, code),
    /** Builds flame scene `code`: 0 candle evening, 1 candle by a door, 2 oil lamp. */
    flame: (code) => new FlameScene(bridge.exports, code),
  };
}
