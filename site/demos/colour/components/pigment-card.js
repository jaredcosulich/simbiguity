// One pigment in the palette: its colour, its reflectance curve on a fixed
// 0–1 scale, its name and a line of history.

import { el } from "./dom.js";
import { curves } from "./curves.js";

/** A card for pigment `p` (`{ name, note, hex, curve }`) from the palette answer. */
export function pigmentCard(p) {
  return el("div", { class: "pigment", title: p.note },
    el("div", { class: "paint", style: { background: p.hex } }),
    curves([{ values: p.curve, colour: "#1b1f27" }], 1, ""),
    el("div", { class: "label" }, p.name),
    el("div", { class: "detail" }, p.note));
}
