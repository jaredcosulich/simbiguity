// waves.js — the browser API for simbiguity's waves engine bridge.
//
//   const { waves } = await loadWaves("./simbiguity_waves_wasm.wasm");
//
// The `Waves` class (strings, pipes and the ripple tank) lives in
// ../simbiguity-waves.js; this module loads and checks the bridge
// (crates/simbiguity-waves-wasm) and hands it out.

import { Waves } from "../simbiguity-waves.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./waves.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "waves";

/** The browser API version this module speaks (`waves_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the waves bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadWaves(source) {
  return wavesApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function wavesFromExports(exports) {
  return wavesApi(bridgeFromExports(exports, SPEC));
}

function wavesApi(bridge) {
  return { bridge, waves: new Waves(bridge.exports) };
}
