// render.js — the browser API for simbiguity's rendering showcase bridge.
//
//   const render = await loadRender("./simbiguity_render_wasm.wasm");
//   const sun = new render.Sun();          // one scene, living inside WASM
//
// The bridge (crates/simbiguity-render-wasm) hosts the renderer's scenes:
// air, camera, flagship, gallery, indirect, landscape, materials, model, night,
// obscura, shadows, sun and weather. Each builds a draw-command buffer in Rust;
// `WebGL2Executor` (../webgl2-executor.js) replays it. The per-scene classes
// live in ../<scene>-bridge.js; this module loads and checks the bridge and
// hands them out together.

import { AIR_ROOMS, airClass } from "../air-bridge.js";
import { cameraClass } from "../camera-bridge.js";
import { flagshipClass } from "../flagship-bridge.js";
import { galleryClass } from "../gallery-bridge.js";
import { SHOTS, indirectClass } from "../indirect-bridge.js";
import { landscapeClass } from "../landscape-bridge.js";
import { materialsClass } from "../materials-bridge.js";
import { modelClass } from "../model-bridge.js";
import { NIGHT_MODES, nightClass } from "../night-bridge.js";
import { OBSCURA_SKIES, obscuraClass } from "../obscura-bridge.js";
import { ROOMS, shadowsClass } from "../shadows-bridge.js";
import { DATES, FACINGS, HAZES, PLACES, sunClass } from "../sun-bridge.js";
import { DEFAULT_SEED, SKIES, WEATHER_VIEWS, weatherClass } from "../weather-bridge.js";
import { worldClass } from "../world-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./render.exports.js";

export {
  AIR_ROOMS,
  DATES,
  DEFAULT_SEED,
  EXPORTS,
  FACINGS,
  HAZES,
  NIGHT_MODES,
  OBSCURA_SKIES,
  PLACES,
  ROOMS,
  SHOTS,
  SKIES,
  WEATHER_VIEWS,
};

/** The export prefix of this bridge. */
export const ENGINE = "render";

/** The browser API version this module speaks (`render_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the render bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadRender(source, options) {
  return renderApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function renderFromExports(exports) {
  return renderApi(bridgeFromExports(exports, SPEC));
}

function renderApi(bridge) {
  const w = bridge.exports;
  const { check } = bridge;
  return {
    bridge,
    tierClassify(probeMs, software, maxTextureDim, coarsePointer, physicalPixels) {
      return w.render_tier_classify(
        probeMs,
        software ? 1 : 0,
        maxTextureDim,
        coarsePointer ? 1 : 0,
        physicalPixels,
      );
    },
    Air: airClass(w, check),
    Camera: cameraClass(w, check),
    Flagship: flagshipClass(w, check),
    Gallery: galleryClass(w, check),
    Indirect: indirectClass(w, check),
    Landscape: landscapeClass(w, check),
    Materials: materialsClass(w, check),
    Model: modelClass(w, check),
    Night: nightClass(w, check),
    Obscura: obscuraClass(w, check),
    Shadows: shadowsClass(w, check),
    Sun: sunClass(w, check),
    Weather: weatherClass(w, check),
    World: worldClass(w, check),
  };
}
