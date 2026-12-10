// panel.js — writes the material library's state and readouts into the
// page: the readouts list, the caption, which view button is pressed, the
// material picker, aging controls and the bulb button. No logic beyond choosing text.

import { captionFor, formatAgeLabel, materialLabel } from "./state.js";

/**
 * Populates a `<select>` element with one `<option>` per slug in `slugs`,
 * formatted with `labelFn`.
 * @param {Document} doc
 * @param {HTMLSelectElement} selectEl
 * @param {readonly string[]} slugs
 * @param {(slug: string) => string} labelFn
 */
export function populateSelect(doc, selectEl, slugs, labelFn) {
  for (const slug of slugs) {
    const opt = doc.createElement("option");
    opt.value = slug;
    opt.textContent = labelFn(slug);
    selectEl.append(opt);
  }
}

/**
 * @param {Document} doc
 * @param {{ view: string, material: string, seed: number, still: boolean, age?: number, env?: string, focus?: string }} state
 * @param {{ textures: number, hashes: string[] }} readouts from `Gallery.readouts()`
 */
export function syncPanel(doc, state, readouts) {
  const text = (id, value) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = value;
  };
  text("r-textures", String(readouts.textures));
  text("r-seed", String(state.seed));
  text("r-hash-a", readouts.hashes[0]);
  text("r-hash-b", readouts.hashes[1]);
  const ageVal = state.age ?? 25;
  text("r-age", formatAgeLabel(ageVal, true));
  text("r-env", materialLabel(state.env ?? "dry-room"));
  const rowAge = doc.getElementById("row-age");
  if (rowAge) rowAge.hidden = state.view !== "aging";
  const rowEnv = doc.getElementById("row-env");
  if (rowEnv) rowEnv.hidden = state.view !== "aging";
  doc.getElementById("row-hash-b").hidden = state.view !== "seeds";
  text("caption", captionFor(state.view));
  for (const b of doc.querySelectorAll("[data-view]")) {
    b.setAttribute("aria-pressed", String(b.dataset.view === state.view));
  }
  doc.getElementById("material-row").hidden = state.view !== "normals";
  doc.getElementById("material").value = state.material;
  const agingControls = doc.getElementById("aging-controls");
  if (agingControls) agingControls.hidden = state.view !== "aging";
  const ageSlider = doc.getElementById("age");
  if (ageSlider) ageSlider.value = String(ageVal);
  const ageOut = doc.getElementById("age-label");
  if (ageOut) ageOut.textContent = formatAgeLabel(ageVal, false);
  const envSelect = doc.getElementById("env");
  if (envSelect) envSelect.value = state.env ?? "dry-room";
  const focusSelect = doc.getElementById("focus");
  if (focusSelect) focusSelect.value = state.focus ?? "all";
  text("pause", state.still ? "Move the bulb" : "Hold the bulb");
}
