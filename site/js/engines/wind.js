// wind.js — the browser API for simbiguity's 3D wind field bridge.
//
//   const wind = await loadWind("./simbiguity_wind_wasm.wasm");
//   const scene = wind.scene("ridge"); // calm, gusty, ridge, forest

import { SCENES, WindScene } from "../wind-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./wind.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "wind";

/** The browser API version this module speaks (`wind_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the wind bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadWind(source) {
  return windApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function windFromExports(exports) {
  return windApi(bridgeFromExports(exports, SPEC));
}

function windApi(bridge) {
  const resolveCode = (which) =>
    typeof which === "number" ? which : (SCENES[which] ?? SCENES.ridge);
  return {
    bridge,
    SCENES,
    /** Builds a wind landscape scene by slug or numeric code. */
    scene: (which) => new WindScene(bridge.exports, resolveCode(which)),
    /** Builds a wind landscape scene directly into custom wind/roughness parameters in one solve. */
    sceneWithConfig: (which, speed, dir, roughness) =>
      new WindScene(bridge.exports, resolveCode(which), { speed, dir, roughness }),
  };
}
