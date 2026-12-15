// fireflies.js — browser API for simbiguity's photorealistic 3D firefly meadow bridge.
//
//   const fireflies = await loadFireflies("./simbiguity_fireflies_wasm.wasm");
//   const scene = fireflies.scene("dusk"); // dusk, waves, torch, wall

import { FirefliesScene, NIGHT_PRESETS, PRESETS } from "../fireflies-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./fireflies.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "fireflies";

/** The browser API version this module speaks (`fireflies_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the 3D firefly meadow bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadFireflies(source) {
  return firefliesApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function firefliesFromExports(exports) {
  return firefliesApi(bridgeFromExports(exports, SPEC));
}

function firefliesApi(bridge) {
  return {
    bridge,
    PRESETS,
    NIGHT_PRESETS,
    /** Builds a 3D firefly meadow scene by preset slug or numeric code. */
    scene: (which, seed = 0) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.dusk);
      return new FirefliesScene(bridge.exports, code, seed);
    },
  };
}
