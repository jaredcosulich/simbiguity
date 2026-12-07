// A titled part of a card: a small heading followed by its body.

import { el } from "./dom.js";

export function renderCardSection(title, body) {
  return [el("h5", {}, title), body];
}
