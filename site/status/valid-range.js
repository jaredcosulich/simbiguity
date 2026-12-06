// The inputs over which a model's answers can be trusted; nothing when unstated.

import { renderCardSection } from "./card-section.js";
import { el } from "./dom.js";

export function renderValidRange(validRange) {
  if (!validRange) return null;
  return renderCardSection("Valid range", el("p", {}, validRange));
}
