// "Two greens": the original and the restorer's copy side by side, how
// different they look, and their two reflectance curves.

import { el } from "./dom.js";
import { swatch } from "./swatch.js";
import { curves } from "./curves.js";
import { recipeText } from "../format.js";

/** The stage's children for the bridge's metamerism answer `r`. */
export function metamerismView(r) {
  return [
    el("div", { class: "swatches" },
      swatch(r.original.hex, r.original.name, "The original paint"),
      swatch(r.copy.hex, r.copy.name, recipeText(r.copy.recipe))),
    el("p", { class: "readout" }, "ΔE₀₀ = ", el("b", {}, r.deltaE.toFixed(2)), ` — the two greens ${r.verdict}.`),
    el("p", { class: "caption" }, `Below 1 is invisible, above 5 obvious. The renderer's 8 spectral bands give ΔE₀₀ ${r.deltaEBands.toFixed(2)}.`),
    curves([
      { values: r.original.curve, colour: r.original.hex },
      { values: r.copy.curve, colour: r.copy.hex, dash: true },
    ]),
    el("p", { class: "caption" }, "Reflectance from 380 nm (violet, left) to 780 nm (deep red, right): solid the original, dashed the restorer's mix."),
  ];
}
