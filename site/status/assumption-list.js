// What a model leaves out, one assumption per bullet; nothing when empty.

import { renderCardSection } from "./card-section.js";
import { el } from "./dom.js";

export function renderAssumptionList(assumptions) {
  if (!assumptions?.length) return null;
  return renderCardSection("Assumptions", el("ul", {}, assumptions.map((a) => el("li", {}, a))));
}
