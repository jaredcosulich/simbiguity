// ice.js — the browser API for simbiguity's 3D frozen-lake and polar-sea bridge.
//
//   const ice = await loadIce("./simbiguity_ice_wasm.wasm");
//   const scene = ice.scene("black-ice"); // turnover, black-ice, snow-flood, safe-load, polar-sea

import { IceScene, LOADS, PRESETS } from "../ice-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./ice.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "ice";

/** The browser API version this module speaks (`ice_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the ice bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadIce(source) {
  return iceApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function iceFromExports(exports) {
  return iceApi(bridgeFromExports(exports, SPEC));
}

function iceApi(bridge) {
  return {
    bridge,
    PRESETS,
    LOADS,
    /** Builds a frozen-lake or polar-sea scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS["black-ice"]);
      return new IceScene(bridge.exports, code);
    },
  };
}
