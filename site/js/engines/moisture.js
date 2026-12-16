// moisture.js — the browser API for simbiguity's moisture transport bridge.
//
//   const moisture = await loadMoisture("./simbiguity_moisture_wasm.wasm");
//   const scene = moisture.scene("cloth"); // paper, cloth, glass, plaster

import { LIQUIDS, MoistureScene, SCENES } from "../moisture-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./moisture.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "moisture";

/** The browser API version this module speaks (`moisture_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the moisture bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadMoisture(source) {
  return moistureApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function moistureFromExports(exports) {
  return moistureApi(bridgeFromExports(exports, SPEC));
}

function moistureApi(bridge) {
  return {
    bridge,
    SCENES,
    LIQUIDS,
    /** Builds a scene by slug ("paper", "cloth", "glass", "plaster") or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.paper);
      return new MoistureScene(bridge.exports, code);
    },
  };
}
