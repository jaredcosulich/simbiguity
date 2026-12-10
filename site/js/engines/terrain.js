// terrain.js — the browser API for simbiguity's landscape-evolution bridge.
//
//   const terrain = await loadTerrain("./simbiguity_terrain_wasm.wasm");
//   const world = terrain.world({ preset: "plateau", seed: 42, size: 128 });
//   world.stepYears(250_000);

import { TERRAIN_PRESETS, TerrainWorld } from "../terrain-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "terrain";

/** The browser API version this module speaks (`terrain_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_terrain_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "terrain_abi_version",
  "terrain_commands_ptr",
  "terrain_encode",
  "terrain_flow_ptr",
  "terrain_free",
  "terrain_hash",
  "terrain_heights_len",
  "terrain_heights_ptr",
  "terrain_lake_mask_ptr",
  "terrain_last_error_len",
  "terrain_last_error_ptr",
  "terrain_layers_ptr",
  "terrain_look",
  "terrain_mesh_count",
  "terrain_mesh_indices_len",
  "terrain_mesh_indices_ptr",
  "terrain_mesh_vertices_len",
  "terrain_mesh_vertices_ptr",
  "terrain_move",
  "terrain_new",
  "terrain_new_preset",
  "terrain_readouts",
  "terrain_readouts_ptr",
  "terrain_reset",
  "terrain_river_mask_ptr",
  "terrain_sediment_ptr",
  "terrain_set_debug_rings",
  "terrain_set_sky",
  "terrain_set_uplift",
  "terrain_set_view",
  "terrain_size",
  "terrain_step",
  "terrain_storm_seconds",
  "terrain_storm_step",
  "terrain_water_ptr",
  "terrain_years",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the terrain bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadTerrain(source) {
  return terrainApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function terrainFromExports(exports) {
  return terrainApi(bridgeFromExports(exports, SPEC));
}

function terrainApi(bridge) {
  return {
    bridge,
    PRESETS: TERRAIN_PRESETS,
    /** Builds an eroded landscape world (`plateau`, `mesa`, `basin`, `storm`). */
    world: (opts = {}) => new TerrainWorld(bridge, opts),
  };
}
