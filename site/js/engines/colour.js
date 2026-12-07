// colour.js — the browser API for simbiguity's colour science bridge.
//
//   import { loadColour } from "./engines/colour.js";
//   const colour = await loadColour("./simbiguity_colour_wasm.wasm");
//   const r = colour.scenes.metamerism(2200);   // two greens under a 2200 K lamp
//
// `Colour` lives in ../colour-bridge.js; this module loads and checks the
// bridge (crates/simbiguity-colour-wasm) and hands it out. Every answer is
// JSON worked out in Rust: colours as "#rrggbb", spectra as 0–1 curves.

import { Colour } from "../colour-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "colour";

/** The browser API version this module speaks (`colour_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_colour_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "colour_abi_version", "colour_blackbody", "colour_fading", "colour_last_error_len",
  "colour_last_error_ptr", "colour_metamerism", "colour_mixing", "colour_palette",
  "colour_text_ptr",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the colour bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadColour(source) {
  return colourApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function colourFromExports(exports) {
  return colourApi(bridgeFromExports(exports, SPEC));
}

function colourApi(bridge) {
  return {
    bridge,
    /** The five scenes (metamerism, mixing, blackbody, fading, palette). */
    scenes: new Colour(bridge.exports),
  };
}
