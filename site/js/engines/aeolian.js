// aeolian.js — the browser API for simbiguity's 3D aeolian sand & snow bridge.
//
//   const aeolian = await loadAeolian("./simbiguity_aeolian_wasm.wasm");
//   const scene = aeolian.scene("barchans"); // barchans, threshold, snowfence, reversal

import { AeolianScene, MATERIALS, SCENES } from "../aeolian-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./aeolian.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "aeolian";

/** The browser API version this module speaks (`aeolian_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the aeolian bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadAeolian(source) {
  return aeolianApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function aeolianFromExports(exports) {
  return aeolianApi(bridgeFromExports(exports, SPEC));
}

function aeolianApi(bridge) {
  return {
    bridge,
    SCENES,
    MATERIALS,
    /** Builds an aeolian dunes scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.barchans);
      return new AeolianScene(bridge.exports, code);
    },
  };
}
