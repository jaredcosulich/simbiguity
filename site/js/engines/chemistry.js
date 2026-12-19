// chemistry.js — the browser API for simbiguity's reaction-rate engine bridge.
//
//   const chemistry = await loadChemistry("./simbiguity_chemistry_wasm.wasm");
//   const scene = chemistry.scene(0);   // 0 letter, 1 painting, 2 radium
//   const flame = chemistry.flame(1);   // 0 candle evening, 1 by a door, 2 oil lamp
//
// `ChemistryScene` and `FlameScene` live in ../chemistry-bridge.js; this
// module loads and checks the bridge (crates/simbiguity-chemistry-wasm) and
// hands them out.

import { CHARTS, ChemistryScene, FLAME_CHARTS, FlameScene } from "../chemistry-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./chemistry.exports.js";

export { CHARTS, EXPORTS, FLAME_CHARTS };

/** The export prefix of this bridge. */
export const ENGINE = "chemistry";

/** The browser API version this module speaks (`chemistry_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the chemistry bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadChemistry(source, options) {
  return chemistryApi(await loadBridge(source, SPEC, options));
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
