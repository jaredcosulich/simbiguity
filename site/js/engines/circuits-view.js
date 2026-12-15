// circuits-view.js — the browser API for simbiguity's 3D circuits bridge:
// a circuit drawn in 3D, plus the puzzle and sandbox boards.
//
//   import { loadCircuitsView } from "./engines/circuits-view.js";
//   const { Circuit3D } = await loadCircuitsView("./simbiguity_circuits_view_wasm.wasm");
//   const view = new Circuit3D({ volts: 12, closed: true });
//
// `Circuit3D` lives in ../simbiguity-render.js; this module loads and checks
// the bridge (crates/simbiguity-circuits-view-wasm) and hands it out. The
// puzzle and sandbox boards are driven through `bridge.exports` (see the
// circuit-puzzles and sandbox demos).

import { viewClasses } from "../simbiguity-render.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./circuits-view.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "circuits_view";

/** The browser API version this module speaks (`circuits_view_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the circuits view bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadCircuitsView(source) {
  return circuitsViewApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function circuitsViewFromExports(exports) {
  return circuitsViewApi(bridgeFromExports(exports, SPEC));
}

function circuitsViewApi(bridge) {
  return { bridge, Circuit3D: viewClasses(bridge.exports).Circuit3D };
}
