// glaciers.js — the browser API for simbiguity's 3D shallow-ice glacier bridge.
//
//   const glaciers = await loadGlaciers("./simbiguity_glaciers_wasm.wasm");
//   const scene = glaciers.scene("grow"); // grow, retreat, carve

import { GlacierScene, SCENES } from "../glaciers-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./glaciers.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "glaciers";

/** The browser API version this module speaks (`glaciers_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the glaciers bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadGlaciers(source) {
  return glaciersApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function glaciersFromExports(exports) {
  return glaciersApi(bridgeFromExports(exports, SPEC));
}

function glaciersApi(bridge) {
  return {
    bridge,
    SCENES,
    /** Builds an alpine glacier scene by slug or numeric code, paired with an optional shared frame host. */
    scene: (which, frameHost = null) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.grow);
      return new GlacierScene(bridge.exports, code, frameHost);
    },
  };
}
