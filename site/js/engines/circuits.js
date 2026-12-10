// circuits.js — the browser API for simbiguity's circuits engine.
//
//   import { loadCircuits } from "./engines/circuits.js";
//   const { Circuit } = await loadCircuits("./simbiguity_circuits_wasm.wasm");
//   const c = new Circuit();
//   const [p, m] = [c.node(), c.node()];
//   c.addBattery(p, m, 12);  // …then solve and read results
//
// The `Circuit` class lives in ../simbiguity.js; this module loads and checks
// the bridge (crates/simbiguity-circuits-wasm) and hands it out.

import { circuitClass } from "../simbiguity.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "circuits";

/** The browser API version this module speaks (`circuits_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_circuits_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "circuits_abi_version", "circuits_add_battery", "circuits_add_bjt", "circuits_add_bulb",
  "circuits_add_capacitor", "circuits_add_cell", "circuits_add_diode", "circuits_add_inductor",
  "circuits_add_led", "circuits_add_opamp", "circuits_add_resistor", "circuits_add_signal",
  "circuits_add_switch", "circuits_add_tungsten_bulb", "circuits_add_vcvs", "circuits_add_wire",
  "circuits_bulb_brightness", "circuits_bulb_kelvin", "circuits_bulb_lumens",
  "circuits_free", "circuits_has_solution", "circuits_issue_kind", "circuits_issue_message",
  "circuits_issue_part", "circuits_last_error_len", "circuits_last_error_ptr",
  "circuits_mem_alloc", "circuits_mem_free", "circuits_new", "circuits_node", "circuits_out_len",
  "circuits_out_ptr", "circuits_plot_commands_len", "circuits_plot_commands_ptr",
  "circuits_plot_draw", "circuits_plot_labels_len", "circuits_plot_labels_ptr",
  "circuits_plot_mesh_count", "circuits_plot_mesh_indices_len", "circuits_plot_mesh_indices_ptr",
  "circuits_plot_mesh_vertices_len", "circuits_plot_mesh_vertices_ptr", "circuits_plot_push",
  "circuits_plot_push2", "circuits_replace_bulb", "circuits_results_len", "circuits_results_ptr",
  "circuits_set_integrator", "circuits_set_value", "circuits_sim_add_probe",
  "circuits_sim_probe_samples_len", "circuits_sim_probe_samples_ptr", "circuits_sim_time",
  "circuits_solve", "circuits_state_of_charge", "circuits_step", "circuits_toggle",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the circuits bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadCircuits(source) {
  return circuitsApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function circuitsFromExports(exports) {
  return circuitsApi(bridgeFromExports(exports, SPEC));
}

function circuitsApi(bridge) {
  return { bridge, Circuit: circuitClass(bridge.exports) };
}
