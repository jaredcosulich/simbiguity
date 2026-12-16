// films.js — browser API for simbiguity's 3D Soap Films & Bubbles bridge.
//
//   const films = await loadFilms("./simbiguity_films_wasm.wasm");
//   const scene = films.scene("bubble", 42); // bubble, catenoid, plateau, foam

import { FilmsScene, SCENES } from "../films-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./films.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "films";

/** The browser API version this module speaks (`films_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the soap-films bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadFilms(source) {
  return filmsApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function filmsFromExports(exports) {
  return filmsApi(bridgeFromExports(exports, SPEC));
}

function filmsApi(bridge) {
  return {
    bridge,
    SCENES,
    /** Builds one of the four 3D soap-film scenes by slug or numeric code. */
    scene: (which = "bubble", seed = 42) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES.bubble);
      return new FilmsScene(bridge.exports, code, seed);
    },
  };
}
