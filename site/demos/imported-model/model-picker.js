// The Chair / Rigged cube / Damaged file buttons (`[data-model]`).

/**
 * Marks the button for `model` pressed and the others not.
 * @param {Document} doc
 * @param {string} model one of MODELS in state.js
 */
export function markPressed(doc, model) {
  for (const b of doc.querySelectorAll("[data-model]")) {
    b.setAttribute("aria-pressed", String(b.dataset.model === model));
  }
}

/**
 * Calls `pick(model)` when a model button is clicked.
 * @param {Document} doc
 * @param {(model: string) => void} pick
 */
export function bindPicker(doc, pick) {
  for (const b of doc.querySelectorAll("[data-model]")) {
    b.addEventListener("click", () => pick(b.dataset.model));
  }
}
