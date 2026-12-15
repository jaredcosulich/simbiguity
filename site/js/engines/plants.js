// plants.js — the browser API for simbiguity's botanical growth bridge.
//
//   const plants = await loadPlants("./simbiguity_plants_wasm.wasm");
//   const garden = plants.scene("field-oak"); // field-oak, crowded-stand, birch-seasons, autumn-maple

import { COMPETITION, FOREST_PRESETS, ForestStand, GardenScene, ROOT_MODES, SCENES, SPECIES } from "../plants-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./plants.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "plants";

/** The browser API version this module speaks (`plants_abi_version`). */
export const ABI_VERSION = 1;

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
