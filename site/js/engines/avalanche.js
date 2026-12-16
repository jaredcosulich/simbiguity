// avalanche.js — the browser API for simbiguity's 3D avalanche & granular debris flow bridge.
//
//   const avalanche = await loadAvalanche("./simbiguity_avalanche_wasm.wasm");
//   const scene = avalanche.scene("dry"); // dry, wet, berm, rock

import { AvalancheScene, CLICK_MODES, PRESETS } from "../avalanche-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./avalanche.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "avalanche";

/** The browser API version this module speaks (`avalanche_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the avalanche bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadAvalanche(source) {
  return avalancheApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function avalancheFromExports(exports) {
  return avalancheApi(bridgeFromExports(exports, SPEC));
}

function avalancheApi(bridge) {
  return {
    bridge,
    PRESETS,
    CLICK_MODES,
    /** Builds an alpine avalanche scene by preset slug or numeric code. */
    scene: (which, slabDepthM = null, warmupS = null) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.dry);
      return new AvalancheScene(bridge.exports, code, slabDepthM, warmupS);
    },
  };
}
