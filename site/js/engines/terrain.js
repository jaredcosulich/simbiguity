// terrain.js — the browser API for simbiguity's landscape-evolution bridge.
//
//   const terrain = await loadTerrain("./simbiguity_terrain_wasm.wasm");
//   const world = terrain.world({ preset: "plateau", seed: 42, size: 128 });
//   world.stepYears(250_000);

import { TERRAIN_PRESETS, TerrainWorld } from "../terrain-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./terrain.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "terrain";

/** The browser API version this module speaks (`terrain_abi_version`). */
export const ABI_VERSION = 1;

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
