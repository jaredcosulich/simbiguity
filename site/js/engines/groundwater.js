// groundwater.js — the browser API for simbiguity's 3D Caves & Groundwater bridge.
//
//   const gw = await loadGroundwater("./simbiguity_groundwater_wasm.wasm");
//   const scene = gw.scene("hillside"); // hillside, well, karst, chamber

import { GroundwaterScene, PRESETS } from "../groundwater-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./groundwater.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "groundwater";

/** The browser API version this module speaks (`groundwater_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the groundwater bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadGroundwater(source) {
  return groundwaterApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function groundwaterFromExports(exports) {
  return groundwaterApi(bridgeFromExports(exports, SPEC));
}

function groundwaterApi(bridge) {
  return {
    bridge,
    PRESETS,
    /** Builds a caves & groundwater showcase scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.hillside);
      return new GroundwaterScene(bridge.exports, code);
    },
  };
}
