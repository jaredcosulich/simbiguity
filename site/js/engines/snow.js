// snow.js — the browser API for simbiguity's snow & lake-ice bridge.
//
//   const snow = await loadSnow("./simbiguity_snow_wasm.wasm");
//   const scene = snow.scene("overnight"); // overnight, thaw, pond, steep, warm

import { CRYSTAL_MODELS, SCENES, SnowCrystal, SnowScene } from "../snow-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./snow.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "snow";

/** The browser API version this module speaks (`snow_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the snow bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadSnow(source) {
  return snowApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function snowFromExports(exports) {
  return snowApi(bridgeFromExports(exports, SPEC));
}

function snowApi(bridge) {
  return {
    bridge,
    SCENES,
    CRYSTAL_MODELS,
    /** Builds a winter garden scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.overnight);
      return new SnowScene(bridge.exports, code);
    },
    /** Builds a hexagonal snow-crystal simulator handle. */
    crystal: (opts) => new SnowCrystal(bridge.exports, opts),
  };
}
