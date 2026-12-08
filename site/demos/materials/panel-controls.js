// panel-controls.js — binds and synchronises the materials demo's readouts,
// bulb/scene preset buttons, and ninth-light verdict banner.

import { ninthVerdict, readoutText } from "./readouts.js";

/**
 * Updates the panel readouts, button `aria-pressed` states, and ninth-light
 * verdict banner from the current view and page state.
 * @param {Document} doc
 * @param {{
 *   readouts: object,
 *   state: { distance: number, lights: number, ninth: boolean },
 *   photoState: { scene: string },
 *   checkLights: (n: number) => string | null,
 * }} ctx
 */
export function syncPanelControls(doc, { readouts, state, photoState, checkLights }) {
  for (const [key, text] of Object.entries(readoutText(readouts, state))) {
    doc.getElementById(`r-${key}`).textContent = text;
  }
  const isMaterials = photoState.scene === "materials";
  for (const b of doc.querySelectorAll("[data-distance]")) {
    b.setAttribute("aria-pressed", String(isMaterials && Number(b.dataset.distance) === state.distance && state.lights === 1));
  }
  for (const b of doc.querySelectorAll("[data-lights]")) {
    b.setAttribute("aria-pressed", String(isMaterials && Number(b.dataset.lights) === state.lights));
  }
  for (const b of doc.querySelectorAll("[data-scene]")) {
    b.setAttribute("aria-pressed", String(b.dataset.scene === photoState.scene));
  }
  const verdict = doc.getElementById("ninth-verdict");
  if (state.ninth) {
    const { text, error } = ninthVerdict(checkLights(9));
    verdict.hidden = false;
    verdict.textContent = text;
    verdict.classList.toggle("error", error);
  } else {
    verdict.hidden = true;
  }
}

/**
 * Wires click handlers for bulb distance, light count, scene presets, and the
 * ninth-light decoder check.
 * @param {Document} doc
 * @param {(nextState: object, nextPhoto?: object) => void} go
 */
export function bindPanelControls(doc, go) {
  for (const b of doc.querySelectorAll("[data-distance]")) {
    b.addEventListener("click", () => go({ distance: Number(b.dataset.distance), lights: 1 }, { scene: "materials" }));
  }
  for (const b of doc.querySelectorAll("[data-lights]")) {
    b.addEventListener("click", () => go({ lights: Number(b.dataset.lights) }, { scene: "materials" }));
  }
  for (const b of doc.querySelectorAll("[data-scene]")) {
    b.addEventListener("click", () => go({}, { scene: b.dataset.scene }));
  }
  doc.getElementById("ninth").addEventListener("click", () => go({ ninth: true }));
}
