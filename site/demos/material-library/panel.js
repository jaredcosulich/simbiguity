// panel.js — writes the material library's state and readouts into the
// page: the readouts list, the caption, which view button is pressed, the
// material picker and the bulb button. No logic beyond choosing text.

import { captionFor } from "./state.js";

/**
 * @param {Document} doc
 * @param {{ view: string, material: string, seed: number, still: boolean }} state
 * @param {{ textures: number, hashes: string[] }} readouts from `Gallery.readouts()`
 */
export function syncPanel(doc, state, readouts) {
  const text = (id, value) => { doc.getElementById(id).textContent = value; };
  text("r-textures", String(readouts.textures));
  text("r-seed", String(state.seed));
  text("r-hash-a", readouts.hashes[0]);
  text("r-hash-b", readouts.hashes[1]);
  doc.getElementById("row-hash-b").hidden = state.view !== "seeds";
  text("caption", captionFor(state.view));
  for (const b of doc.querySelectorAll("[data-view]")) {
    b.setAttribute("aria-pressed", String(b.dataset.view === state.view));
  }
  doc.getElementById("material-row").hidden = state.view !== "normals";
  doc.getElementById("material").value = state.material;
  text("pause", state.still ? "Move the bulb" : "Hold the bulb");
}
