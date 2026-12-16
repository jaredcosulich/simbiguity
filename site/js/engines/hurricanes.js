// hurricanes.js — the browser API for simbiguity's 3D Hurricanes bridge.
//
//   const hurricanes = await loadHurricanes("./simbiguity_hurricanes_wasm.wasm");
//   const scene = hurricanes.scene("orbit"); // orbit, eye, sst-warm, landfall, southern, equator

import { CAMERA_MODES, HurricaneScene, PRESETS } from "../hurricanes-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./hurricanes.exports.js";

export { CAMERA_MODES, EXPORTS, PRESETS };

/** The export prefix of this bridge. */
export const ENGINE = "hurricanes";

/** The browser API version this module speaks (`hurricanes_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the hurricanes bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadHurricanes(source) {
  return hurricanesApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function hurricanesFromExports(exports) {
  return hurricanesApi(bridgeFromExports(exports, SPEC));
}

function hurricanesApi(bridge) {
  return {
    bridge,
    PRESETS,
    CAMERA_MODES,
    /** Builds a 3D hurricane showcase scene by preset slug or numeric code. */
    scene: (which = "orbit") => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.orbit);
      return new HurricaneScene(bridge.exports, code);
    },
  };
}
