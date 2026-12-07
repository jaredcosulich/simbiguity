// "The pigments": every pigment as a card in a grid, and what they were
// measured in.

import { el } from "./dom.js";
import { pigmentCard } from "./pigment-card.js";

/** The stage's children for the bridge's palette answer `r`. */
export function paletteView(r) {
  const grid = el("div", { class: "palette" }, ...r.pigments.map(pigmentCard));
  return [grid, el("p", { class: "caption" }, `Measured in ${r.binder}.`)];
}
