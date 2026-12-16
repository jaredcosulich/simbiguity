// flocks.js — the browser API for simbiguity's collective-motion bridge.
//
//   const flocks = await loadFlocks("./simbiguity_flocks_wasm.wasm");
//   const scene = flocks.scene("murmuration"); // murmuration, sardines, vicsek, single

import { FlockScene, SCENES } from "../flocks-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./flocks.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "flocks";

/** The browser API version this module speaks (`flocks_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the flocks bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadFlocks(source) {
  return flocksApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function flocksFromExports(exports) {
  return flocksApi(bridgeFromExports(exports, SPEC));
}

function flocksApi(bridge) {
  return {
    bridge,
    SCENES,
    /** Builds a scene by slug ("murmuration", "sardines", "vicsek", "single") or numeric code. */
    scene: (which, { count = 0, seed = 42 } = {}) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.murmuration);
      return new FlockScene(bridge.exports, code, count, seed);
    },
  };
}
