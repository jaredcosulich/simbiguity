// walk.js — the browser API for simbiguity's walkable-room bridge.
//
//   const { Walk } = await loadWalk("./simbiguity_walk_wasm.wasm");
//
// The `Walk` class itself lives in ../walk-bridge.js; this module loads and
// checks the bridge (crates/simbiguity-walk-wasm) and hands it out.

import { walkClass } from "../walk-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./walk.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "walk";

/** The browser API version this module speaks (`walk_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the walk bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadWalk(source, options) {
  return walkApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function walkFromExports(exports) {
  return walkApi(bridgeFromExports(exports, SPEC));
}

function walkApi(bridge) {
  return { bridge, Walk: walkClass(bridge.exports, bridge.check, new TextDecoder()) };
}
