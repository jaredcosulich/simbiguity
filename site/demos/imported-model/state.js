// URL hash ⇄ which model the page shows, and the import log as list items.
// Pure: no DOM.

/** The models the page can show, each an `.sbmesh` under site/models/. */
export const MODELS = Object.freeze([
  "chair",
  "blender_attenuation",
  "boulder_01",
  "boulder_02",
  "ceramic_vase",
  "brass_vase",
  "alarm_clock",
  "brass_lantern",
  "scanned_chair",
  "triplanar",
  "skinned",
  "corrupt",
]);

/** `#model=skinned` → `{ model: "skinned" }`; anything unknown → the chair. */
export function stateFromHash(hash) {
  const params = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const model = params.get("model");
  return { model: MODELS.includes(model) ? model : "chair" };
}

/** The hash for a state; the default (chair) has none. */
export function hashFromState(state) {
  return state.model === "chair" ? "" : `#model=${state.model}`;
}

/**
 * The importer's log (`<name>.import.txt`) as list items: lines starting
 * `warning: ` become `{ warning: true, text }` without the prefix.
 * @param {string} text
 */
export function logLines(text) {
  return String(text)
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0)
    .map((l) => (l.startsWith("warning: ") ? { warning: true, text: l.slice(9) } : { warning: false, text: l }));
}

/**
 * The sentence under "This model could not be loaded": the reader's own
 * error message, quoted, ending in one full stop.
 * @param {string} message the decoder's error sentence
 */
export function failedReason(message) {
  const m = String(message).trim().replace(/\.+$/, "");
  return `The reader says: ${m}.`;
}

/**
 * The log shown for a file the reader refused: whatever the importer said,
 * then a warning naming how many bytes were refused.
 * @param {string} logText the `<name>.import.txt` contents ("" if missing)
 * @param {number} byteCount the size of the refused file
 */
export function failureLog(logText, byteCount) {
  return [
    ...logLines(logText),
    { warning: true, text: `${byteCount.toLocaleString("en")} bytes; the reader refused them` },
  ];
}

/** Readouts as display strings. */
export function readoutText(r) {
  return {
    parts: String(r.parts),
    vertices: r.vertices.toLocaleString("en"),
    triangles: r.triangles.toLocaleString("en"),
    size: `${r.size.map((x) => x.toFixed(2)).join(" × ")} m`,
  };
}
