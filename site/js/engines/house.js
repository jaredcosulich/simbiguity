// house.js — the browser API for simbiguity's walk-through house bridge.
//
//   const { House } = await loadHouse("./simbiguity_house_wasm.wasm");
//
// The `House` class itself lives in ../house-bridge.js; this module loads and
// checks the bridge (crates/simbiguity-house-wasm) and hands it out.

import { houseClass } from "../house-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./house.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "house";

/** The browser API version this module speaks (`house_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the house bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadHouse(source, options) {
  return houseApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function houseFromExports(exports) {
  return houseApi(bridgeFromExports(exports, SPEC));
}

function houseApi(bridge) {
  return { bridge, House: houseClass(bridge.exports, bridge.check) };
}
