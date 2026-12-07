// thermal.js — the browser API for simbiguity's heat engine bridge.
//
//   import { loadThermal } from "./engines/thermal.js";
//   const thermal = await loadThermal("./simbiguity_thermal_wasm.wasm");
//   const scene = thermal.scene(0);   // a scene, by the number Rust uses
//
// `ThermalScene` lives in ../thermal-bridge.js; this module loads and checks
// the bridge (crates/simbiguity-thermal-wasm) and hands it out.

import { ThermalScene } from "../thermal-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "thermal";

/** The browser API version this module speaks (`thermal_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_thermal_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "thermal_abi_version", "thermal_advance", "thermal_commands_len", "thermal_commands_ptr",
  "thermal_draw", "thermal_free", "thermal_labels_len", "thermal_labels_ptr",
  "thermal_last_error_len", "thermal_last_error_ptr", "thermal_mesh_count",
  "thermal_mesh_indices_len", "thermal_mesh_indices_ptr", "thermal_mesh_vertices_len",
  "thermal_mesh_vertices_ptr", "thermal_new", "thermal_readouts", "thermal_set_heater",
  "thermal_text_ptr",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the thermal bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadThermal(source) {
  return thermalApi(await loadBridge(source, SPEC));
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
