// evolution.js — the browser API for simbiguity's Evolution & Peppered Moth bridge.
//
//   const evo = await loadEvolution("./simbiguity_evolution_wasm.wasm");
//   const scene = evo.scene("industrial-1895");

import { EvolutionScene, PRESETS } from "../evolution-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./evolution.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "evolution";

/** The browser API version this module speaks (`evolution_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the evolution bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadEvolution(source) {
  return evolutionApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function evolutionFromExports(exports) {
  return evolutionApi(bridgeFromExports(exports, SPEC));
}

function evolutionApi(bridge) {
  return {
    bridge,
    PRESETS,
    /** Builds a 3D woodland evolution scene by slug or numeric preset code. */
    scene(which = "clean-1848") {
      const code =
        typeof which === "number" ? which : (PRESETS[which] ?? PRESETS["clean-1848"]);
      return new EvolutionScene(bridge.exports, code);
    },
    /** Nagylaki's closed-form step-cline width √(3m / s) in demes. */
    stepClineWidth(migration, s) {
      return bridge.exports.evolution_step_cline_width(migration, s);
    },
    /** Closed-form step-cline allele frequency p(x) at signed distance x (demes). */
    stepClineFrequency(migration, s, x) {
      return bridge.exports.evolution_step_cline_frequency(migration, s, x);
    },
  };
}
