// thermal.js — the browser API for simbiguity's heat engine bridge.
//
//   const thermal = await loadThermal("./simbiguity_thermal_wasm.wasm");
//   const scene = thermal.scene(0);   // a scene, by the number Rust uses
//
// `ThermalScene` lives in ../thermal-bridge.js; this module loads and checks
// the bridge (crates/simbiguity-thermal-wasm) and hands it out.

import { ThermalScene } from "../thermal-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./thermal.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "thermal";

/** The browser API version this module speaks (`thermal_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the thermal bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadThermal(source, options) {
  return thermalApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function thermalFromExports(exports) {
  return thermalApi(bridgeFromExports(exports, SPEC));
}

function thermalApi(bridge) {
  return {
    bridge,
    /** Builds scene number `code` (see crates/simbiguity-thermal-wasm). */
    scene: (code) => new ThermalScene(bridge.exports, code),
  };
}
