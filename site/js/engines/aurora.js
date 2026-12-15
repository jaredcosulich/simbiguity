// aurora.js — the browser API for simbiguity's 3D polar aurora & magnetosphere bridge.
//
//   const aurora = await loadAurora("./simbiguity_aurora_wasm.wasm");
//   const scene = aurora.scene("quiet"); // quiet, substorm, sar, dipole

import { AuroraScene, PRESETS } from "../aurora-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./aurora.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "aurora";

/** The browser API version this module speaks (`aurora_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the aurora bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadAurora(source) {
  return auroraApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function auroraFromExports(exports) {
  return auroraApi(bridgeFromExports(exports, SPEC));
}

function auroraApi(bridge) {
  return {
    bridge,
    PRESETS,
    /** Builds an aurora or dipole magnetic bottle scene by slug or numeric code. */
    scene: (which) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.quiet);
      return new AuroraScene(bridge.exports, code);
    },
  };
}
