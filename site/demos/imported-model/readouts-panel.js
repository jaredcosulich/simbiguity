// The readouts list beside the view: file name, parts, vertices, triangles, size.

import { readoutText } from "./state.js";

/** The `<dd id="r-…">` slots filled from a model's readouts. */
const KEYS = ["parts", "vertices", "triangles", "size"];

/**
 * Shows `r` (a model's readouts) in the panel, or dashes when `r` is null
 * (no model loaded, e.g. a damaged file).
 * @param {Document} doc
 * @param {{ parts: number, vertices: number, triangles: number, size: number[] } | null} r
 */
export function renderReadouts(doc, r) {
  const text = r ? readoutText(r) : null;
  for (const key of KEYS) {
    doc.getElementById(`r-${key}`).textContent = text ? text[key] : "–";
  }
}

/** Shows which `.sbmesh` file is being read. */
export function renderFileName(doc, model) {
  doc.getElementById("r-file").textContent = `${model}.sbmesh`;
}
