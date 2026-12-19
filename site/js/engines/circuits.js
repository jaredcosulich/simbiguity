// circuits.js — the browser API for simbiguity's circuits engine.
//
//   const { Circuit } = await loadCircuits("./simbiguity_circuits_wasm.wasm");
//   const c = new Circuit();
//   const [p, m] = [c.node(), c.node()];
//   c.battery(p, m, 12);  // …then solve and read results
//
// The `Circuit` class lives in ../simbiguity.js; this module loads and checks
// the bridge (crates/simbiguity-circuits-wasm) and hands it out.

import { circuitClass, IssueKind, SimbiguityError } from "../simbiguity.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./circuits.exports.js";

export { EXPORTS, IssueKind, SimbiguityError };

/** The export prefix of this bridge. */
export const ENGINE = "circuits";

/** The browser API version this module speaks (`circuits_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the circuits bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadCircuits(source, options) {
  return circuitsApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function circuitsFromExports(exports) {
  return circuitsApi(bridgeFromExports(exports, SPEC));
}

function circuitsApi(bridge) {
  return { bridge, Circuit: circuitClass(bridge.exports) };
}
