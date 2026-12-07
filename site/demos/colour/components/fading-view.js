// "Fading": each aged pigment beside the swatch as it was painted, with how
// different they look.

import { el } from "./dom.js";
import { swatch } from "./swatch.js";
import { percent } from "../format.js";

/** The stage's children for the bridge's fading answer `r`. */
export function fadingView(r) {
  return r.swatches.map((s) => el("div", {},
    el("div", { class: "swatches" },
      swatch(s.new, `${s.name}, as painted`, ""),
      swatch(s.aged, `${s.name}, ${percent(r.amount)} % changed`, s.change)),
    el("p", { class: "readout" }, "ΔE₀₀ = ", el("b", {}, s.deltaE.toFixed(2)), ` — they ${s.verdict}.`)));
}
