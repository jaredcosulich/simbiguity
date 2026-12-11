// readouts.js — words for the walk demo's numbers. Pure except
// `writeReadouts`, which puts them into the page's `r-*` elements.

import { formatLuminance } from "../../js/exposure-format.js";

/**
 * The panel's texts for one set of readouts (see walk-bridge.js), keyed
 * by element id.
 * @param {ReturnType<import("../../js/walk-bridge.js").walkReadoutsFromArray>} r
 * @param {string} label name of what is under the crosshair
 */
export function readoutTexts(r, label) {
  return {
    "r-feet": `${r.y.toFixed(2)} m`,
    "r-where": `${r.x.toFixed(1)}, ${r.z.toFixed(1)}`,
    "r-ground": r.grounded ? "on the ground" : "in the air",
    "r-speed": `${r.speed.toFixed(2)} m/s`,
    "r-fall": `${r.verticalSpeed.toFixed(2)} m/s`,
    "r-slope": r.grounded ? `${r.slope.toFixed(0)}°` : "–",
    "r-target": label || "nothing",
    "r-distance": label ? `${r.targetDistance.toFixed(2)} m` : "–",
    "r-props": `${r.moving} moving, ${r.asleep} asleep`,
    "r-ramp-mu": `${r.rampFriction.toFixed(2)} ${r.rampFriction > TAN_RAMP ? ">" : "<"} ${TAN_RAMP.toFixed(2)}`,
    "r-ramp-crate": r.rampCrateSpeed > 0.005 ? `sliding, ${r.rampCrateSpeed.toFixed(2)} m/s` : "at rest",
    "r-ev": Number.isFinite(r.ev100) ? `EV ${r.ev100.toFixed(1)}` : "–",
    "r-adapt": formatLuminance(r.adaptationLuminance),
  };
}

/** tan 20°: the friction the ramp crate needs to stay put. */
export const TAN_RAMP = Math.tan((20 * Math.PI) / 180);

/**
 * Writes each text into the element with its id.
 * @param {{ getElementById(id: string): { textContent: string } | null }} doc
 * @param {Record<string, string>} texts from `readoutTexts`
 */
export function writeReadouts(doc, texts) {
  for (const [id, text] of Object.entries(texts)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}
