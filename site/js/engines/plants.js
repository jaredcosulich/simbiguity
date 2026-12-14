// plants.js — the browser API for simbiguity's botanical growth bridge.
//
//   const plants = await loadPlants("./simbiguity_plants_wasm.wasm");
//   const garden = plants.scene("field-oak"); // field-oak, crowded-stand, birch-seasons, autumn-maple

import { COMPETITION, FOREST_PRESETS, ForestStand, GardenScene, ROOT_MODES, SCENES, SPECIES } from "../plants-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "plants";

/** The browser API version this module speaks (`plants_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_plants_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "plants_abi_version",
  "plants_chart_commands_len",
  "plants_chart_commands_ptr",
  "plants_chart_draw",
  "plants_chart_labels_len",
  "plants_chart_labels_ptr",
  "plants_chart_mesh_count",
  "plants_chart_mesh_indices_len",
  "plants_chart_mesh_indices_ptr",
  "plants_chart_mesh_vertices_len",
  "plants_chart_mesh_vertices_ptr",
  "plants_commands_ptr",
  "plants_encode",
  "plants_fall_drop_single",
  "plants_fall_instance_count",
  "plants_fall_instances_len",
  "plants_fall_instances_ptr",
  "plants_fall_set_mode",
  "plants_fall_step",
  "plants_fall_trajectory_len",
  "plants_fall_trajectory_ptr",
  "plants_forest_disturb_rect",
  "plants_forest_fallen_len",
  "plants_forest_fallen_ptr",
  "plants_forest_fell_at",
  "plants_forest_free",
  "plants_forest_history_len",
  "plants_forest_history_ptr",
  "plants_forest_inspect_tree",
  "plants_forest_instances_len",
  "plants_forest_instances_ptr",
  "plants_forest_light_grid_len",
  "plants_forest_light_grid_ptr",
  "plants_forest_new",
  "plants_forest_readouts",
  "plants_forest_set_year",
  "plants_forest_step",
  "plants_forest_storm",
  "plants_forest_text_ptr",
  "plants_free",
  "plants_grow_year",
  "plants_last_error_len",
  "plants_last_error_ptr",
  "plants_mesh_count",
  "plants_mesh_indices_len",
  "plants_mesh_indices_ptr",
  "plants_mesh_version",
  "plants_mesh_vertices_len",
  "plants_mesh_vertices_ptr",
  "plants_new",
  "plants_orbit",
  "plants_readouts",
  "plants_reset_roots",
  "plants_root_segments_len",
  "plants_root_segments_ptr",
  "plants_rings_bake_end_grain",
  "plants_rings_bake_plank",
  "plants_rings_compute",
  "plants_rings_pixels_ptr",
  "plants_set_age",
  "plants_set_competition",
  "plants_set_drought",
  "plants_set_season",
  "plants_set_species",
  "plants_set_sun_hour",
  "plants_set_wind",
  "plants_soil_dims",
  "plants_soil_moisture_len",
  "plants_soil_moisture_ptr",
  "plants_step_roots",
  "plants_step_wind",
  "plants_text_ptr",
  "plants_water_soil",
  "plants_zoom",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the plants bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadPlants(source) {
  return plantsApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function plantsFromExports(exports) {
  return plantsApi(bridgeFromExports(exports, SPEC));
}

function plantsApi(bridge) {
  return {
    bridge,
    SCENES,
    SPECIES,
    COMPETITION,
    ROOT_MODES,
    FOREST_PRESETS,
    /** Builds a garden scene by slug ("field-oak", "crowded-stand", "birch-seasons", "autumn-maple", "birch-breeze", "storm-sapling", "meadow-gusts", "autumn-fall", "samara-dispersal", "root-taproot", "root-hydrotropism", "root-drought", "root-competition") or numeric code. */
    scene: (which, { species = 0xffffffff, age = 0, seed = 42 } = {}) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES["field-oak"]);
      const spCode = typeof species === "string" ? (SPECIES[species] ?? 0xffffffff) : species;
      return new GardenScene(bridge.exports, code, spCode, age, seed);
    },
    /** Builds an individual-based forest gap model by preset slug ("succession", "storm-gap", "plantation") or code. */
    forest: (which = "succession", { seed = 42 } = {}) => {
      const code = typeof which === "number" ? which : (FOREST_PRESETS[which] ?? FOREST_PRESETS.succession);
      return new ForestStand(bridge.exports, code, seed);
    },
  };
}
