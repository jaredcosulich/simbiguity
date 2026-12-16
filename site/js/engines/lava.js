// lava.js — the browser API for simbiguity's 3D cooling Bingham lava bridge.
//
//   const lava = await loadLava("./simbiguity_lava_wasm.wasm");
//   const scene = lava.scene("channel"); // channel, stall, compare

import { LAVA_KINDS, LavaScene, SCENES } from "../lava-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./lava.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "lava";

/** The browser API version this module speaks (`lava_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the lava bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadLava(source) {
  return lavaApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function lavaFromExports(exports) {
  return lavaApi(bridgeFromExports(exports, SPEC));
}

function lavaApi(bridge) {
  return {
    bridge,
    SCENES,
    LAVA_KINDS,
    /** Builds a volcanic lava flow scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.channel);
      return new LavaScene(bridge.exports, code);
    },
  };
}
