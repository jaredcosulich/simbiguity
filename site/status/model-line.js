// The one-line idealised model a capability computes, e.g.
// "Model: a point mass on a massless, rigid rod."

import { el } from "./dom.js";

export function renderModelLine(model) {
  return el("p", { class: "model" }, el("span", { class: "label" }, "Model"), model);
}
