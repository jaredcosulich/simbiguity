// orbits.js — the browser API for simbiguity's 3D Solar System & orbital
// dynamics bridge (`simbiguity-orbits-wasm`).
//
//   const orbits = await loadOrbits("./simbiguity_orbits_wasm.wasm");
//   const scene = orbits.scene("inner", 42); // inner, hohmann, trojans, resonance, showdown

import {
  INTEGRATORS,
  OrbitsScene,
  PRESETS,
  SCALES,
  TARGETS,
} from "../orbits-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./orbits.exports.js";

export { EXPORTS, INTEGRATORS, PRESETS, SCALES, TARGETS };

/** The export prefix of this bridge. */
export const ENGINE = "orbits";

/** The browser API version this module speaks (`orbits_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the orbits bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadOrbits(source) {
  return orbitsApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function orbitsFromExports(exports) {
  return orbitsApi(bridgeFromExports(exports, SPEC));
}

function orbitsApi(bridge) {
  return {
    bridge,
    PRESETS,
    SCALES,
    INTEGRATORS,
    TARGETS,
    /** Builds a 3D solar-system scene by preset slug or numeric code. */
    scene: (which = "inner", seed = 42) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.inner);
      return new OrbitsScene(bridge.exports, code, seed);
    },
  };
}
