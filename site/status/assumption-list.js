// What a model leaves out, one assumption per bullet; nothing when empty.
// Each item is either a plain string or `{ text, breaks, watch }`.

import { renderAssumptionEdge } from "./assumption-edge.js";
import { renderCardSection } from "./card-section.js";
import { el } from "./dom.js";

function renderAssumptionItem(assumption) {
  if (typeof assumption === "string") {
    return el("li", {}, assumption);
  }
  const text = assumption?.text ?? "";
  const edge = renderAssumptionEdge(assumption);
  if (!edge) {
    return el("li", {}, text);
  }
  return el("li", { class: "assumption-with-edge" }, text, edge);
}

export function renderAssumptionList(assumptions) {
  if (!assumptions?.length) return null;
  return renderCardSection("Assumptions", el("ul", {}, assumptions.map(renderAssumptionItem)));
}
