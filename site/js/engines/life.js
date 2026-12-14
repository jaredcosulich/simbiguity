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

/** The export prefix of this bridge. */
export const ENGINE = "life";

/** The browser API version this module speaks (`life_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_life_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "life_abi_version",
  "life_commands_len",
  "life_commands_ptr",
  "life_draw",
  "life_free",
  "life_labels_len",
  "life_labels_ptr",
  "life_last_error_len",
  "life_last_error_ptr",
  "life_mesh_count",
  "life_mesh_indices_len",
  "life_mesh_indices_ptr",
  "life_mesh_vertices_len",
  "life_mesh_vertices_ptr",
  "life_new",
  "life_readouts",
  "life_run_season",
  "life_set_cross",
  "life_set_cycles",
  "life_set_daisyworld",
  "life_set_garden",
  "life_set_spatial",
  "life_spatial_action",
  "life_spatial_rgba_len",
  "life_spatial_rgba_ptr",
  "life_step",
  "life_text_ptr",
]);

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
