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
import { EXPORTS } from "./fluids.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "fluids";

/** The browser API version this module speaks (`fluids_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the fluids bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadFluids(source, options) {
  return fluidsApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function fluidsFromExports(exports) {
  return fluidsApi(bridgeFromExports(exports, SPEC));
}

function fluidsApi(bridge) {
  return { bridge, fluids: new Fluids(bridge.exports) };
}
