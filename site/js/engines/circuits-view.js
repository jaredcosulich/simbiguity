// circuits-view.js — the browser API for simbiguity's 3D circuits bridge:
// a circuit drawn in 3D, plus the puzzle and sandbox boards.
//
//   import { loadCircuitsView } from "./engines/circuits-view.js";
//   const { Circuit3D } = await loadCircuitsView("./simbiguity_circuits_view_wasm.wasm");
//   const view = new Circuit3D({ volts: 12, closed: true });
//
// `Circuit3D` lives in ../simbiguity-render.js; this module loads and checks
// the bridge (crates/simbiguity-circuits-view-wasm) and hands it out. The
// puzzle and sandbox boards are driven through `bridge.exports` (see the
// circuit-puzzles and sandbox demos).

import { viewClasses } from "../simbiguity-render.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "circuits_view";

/** The browser API version this module speaks (`circuits_view_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_circuits_view_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "circuits_view_abi_version", "circuits_view_add_probe", "circuits_view_advance",
  "circuits_view_commands_ptr", "circuits_view_encode", "circuits_view_free",
  "circuits_view_last_error_len", "circuits_view_last_error_ptr", "circuits_view_mem_alloc",
  "circuits_view_mem_free", "circuits_view_mesh_count", "circuits_view_mesh_indices_len",
  "circuits_view_mesh_indices_ptr", "circuits_view_mesh_vertices_len",
  "circuits_view_mesh_vertices_ptr", "circuits_view_new", "circuits_view_new_from_layout",
  "circuits_view_orbit", "circuits_view_out_len", "circuits_view_out_ptr",
  "circuits_view_part_count", "circuits_view_part_kind", "circuits_view_pick",
  "circuits_view_probe_samples_len", "circuits_view_probe_samples_ptr",
  "circuits_view_puzzle_goal_count", "circuits_view_puzzle_goal_status",
  "circuits_view_puzzle_goal_text", "circuits_view_puzzle_issue_text",
  "circuits_view_puzzle_level_count", "circuits_view_puzzle_level_title",
  "circuits_view_puzzle_load", "circuits_view_puzzle_load_share", "circuits_view_puzzle_part_cell",
  "circuits_view_puzzle_pick_cell", "circuits_view_puzzle_place", "circuits_view_puzzle_redo",
  "circuits_view_puzzle_remove", "circuits_view_puzzle_reset", "circuits_view_puzzle_share",
  "circuits_view_puzzle_undo", "circuits_view_readouts", "circuits_view_readouts_ptr",
  "circuits_view_replace_bulb", "circuits_view_sandbox_issue_text",
  "circuits_view_sandbox_load_share", "circuits_view_sandbox_new",
  "circuits_view_sandbox_part_cell", "circuits_view_sandbox_part_info",
  "circuits_view_sandbox_pick_cell", "circuits_view_sandbox_place", "circuits_view_sandbox_redo",
  "circuits_view_sandbox_remove", "circuits_view_sandbox_reset", "circuits_view_sandbox_set_value",
  "circuits_view_sandbox_share", "circuits_view_sandbox_undo", "circuits_view_seek",
  "circuits_view_set_camera", "circuits_view_set_volts", "circuits_view_toggle",
  "circuits_view_toggle_part", "circuits_view_vertex_stride", "circuits_view_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the circuits view bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadCircuitsView(source) {
  return circuitsViewApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function circuitsViewFromExports(exports) {
  return circuitsViewApi(bridgeFromExports(exports, SPEC));
}

function circuitsViewApi(bridge) {
  return { bridge, Circuit3D: viewClasses(bridge.exports).Circuit3D };
}
