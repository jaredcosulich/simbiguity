// The stage: asks the bridge for the chosen scene and builds its view.

import { metamerismView } from "./metamerism-view.js";
import { mixingView } from "./mixing-view.js";
import { blackbodyView } from "./blackbody-view.js";
import { fadingView } from "./fading-view.js";
import { paletteView } from "./palette-view.js";

/** Black-body strip: 1500 K to 10 000 K in 120 steps. Mixing: 10 steps. */
export const BLACKBODY_RANGE = Object.freeze([1500, 10000, 120]);
export const MIX_STEPS = 10;

/**
 * `{ light, children }` for `scene` under `kelvin` (0 = daylight), with
 * `fade` per cent of ageing. `light` is null for the black-body strip.
 */
export function sceneView(colour, scene, kelvin, fade) {
  switch (scene) {
    case "mixing": {
      const r = colour.mixing(kelvin, MIX_STEPS);
      return { light: r.light, children: mixingView(r) };
    }
    case "blackbody":
      return { light: null, children: blackbodyView(colour.blackbody(...BLACKBODY_RANGE)) };
    case "fading": {
      const r = colour.fading(fade / 100, kelvin);
      return { light: r.light, children: fadingView(r) };
    }
    case "palette": {
      const r = colour.palette(kelvin);
      return { light: r.light, children: paletteView(r) };
    }
    default: {
      const r = colour.metamerism(kelvin);
      return { light: r.light, children: metamerismView(r) };
    }
  }
}
