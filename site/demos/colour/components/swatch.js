// A painted swatch: a block of colour with a bold name and a muted detail.

import { el } from "./dom.js";

/** A swatch of `hex` named `label`, with `detail` underneath. */
export function swatch(hex, label, detail) {
  return el("div", { class: "swatch" },
    el("div", { class: "paint", style: { background: hex } }),
    el("div", { class: "label" }, label),
    el("div", { class: "detail" }, detail));
}
