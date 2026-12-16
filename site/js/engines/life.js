// life.js — the browser API for simbiguity's ecology and Mendelian genetics bridge.
//
//   const life = await loadLife("./simbiguity_life_wasm.wasm");
//   const scene = life.scene("garden"); // cycles, garden, vines, mendel, daisyworld, spatial

import {
  CROSS_MODES,
  LifeScene,
  SCENES,
  SPATIAL_PRESETS_CODE,
  SPATIAL_TOOLS,
} from "../life-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./life.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "life";

/** The browser API version this module speaks (`life_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the life bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadLife(source) {
  return lifeApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function lifeFromExports(exports) {
  return lifeApi(bridgeFromExports(exports, SPEC));
}

function lifeApi(bridge) {
  return {
    bridge,
    SCENES,
    CROSS_MODES,
    SPATIAL_PRESETS_CODE,
    SPATIAL_TOOLS,
    /** Builds a scene by slug ("cycles", "garden", "vines", "mendel", "daisyworld", "spatial") or numeric code. */
    scene: (which, { seed = 42 } = {}) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.garden);
      return new LifeScene(bridge.exports, code, seed);
    },
  };
}
