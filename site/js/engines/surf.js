// surf.js — browser API for simbiguity's 3D breaking-surf and rip-current bridge.
//
//   const surf = await loadSurf("./simbiguity_surf_wasm.wasm");
//   const scene = surf.scene("plunging"); // spilling, plunging, rip, longshore

import { PRESETS, SurfScene } from "../surf-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./surf.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "surf";

/** The browser API version this module speaks (`surf_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the coastal surf bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadSurf(source) {
  return surfApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function surfFromExports(exports) {
  return surfApi(bridgeFromExports(exports, SPEC));
}

function surfApi(bridge) {
  return {
    bridge,
    PRESETS,
    /** Builds a 3D coastal beach surf scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.plunging);
      return new SurfScene(bridge.exports, code);
    },
  };
}
