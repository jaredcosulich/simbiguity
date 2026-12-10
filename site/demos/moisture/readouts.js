// readouts.js — formats live moisture physics readouts and writes them to the
// side panel. Pure formatting functions are unit-tested in Node.

import { formatDuration } from "./state.js";

/**
 * Formats the numeric physics readouts from `MoistureScene.readouts()` into
 * display strings for the side panel. Pure.
 * @param {Record<string, any>} r
 * @param {string} scene
 */
export function readoutText(r, scene) {
  const porous = r.porosity_pct > 0
    ? `${r.porosity_pct.toFixed(0)} % · ${r.sorptivity_mm_sqrt_s.toFixed(2)} mm/√s`
    : "Non-porous (0 %)";
  const text = {
    time: formatDuration(r.time_s),
    material: r.material,
    porous,
    es: `${r.es_kpa.toFixed(3)} kPa`,
    vpd: `${r.vpd_kpa.toFixed(3)} kPa`,
    absorbed: `${r.absorbed_ul.toFixed(3)} µL`,
    surface: `${r.surface_ul.toFixed(3)} µL`,
  };
  if (scene === "cloth") text.ring = `${r.ring_ratio.toFixed(2)}×`;
  if (scene === "paper") text.grain = `${r.grain_aspect.toFixed(2)}×`;
  if (scene === "plaster") {
    text.warm = `${r.mean_sat_pct.toFixed(1)} %`;
    text.cold = `${r.cold_sat_pct.toFixed(1)} %`;
  }
  return text;
}

/**
 * Which scene-specific readout rows and notes should be visible for `scene`. Pure.
 * @param {string} scene
 */
export function readoutVisibility(scene) {
  const isPaper = scene === "paper";
  const isCloth = scene === "cloth";
  const isPlaster = scene === "plaster";
  return {
    "row-ring": isCloth,
    "why-ring": isCloth,
    "row-grain": isPaper,
    "why-grain": isPaper,
    "row-warm": isPlaster,
    "row-cold": isPlaster,
    "why-plaster": isPlaster,
  };
}

/** Writes formatted readout values and toggles scene-specific rows in `doc`. */
export function writeReadouts(doc, r, scene) {
  const text = readoutText(r, scene);
  for (const [key, value] of Object.entries(text)) {
    doc.getElementById(`r-${key}`).textContent = value;
  }
  const vis = readoutVisibility(scene);
  for (const [id, shown] of Object.entries(vis)) {
    doc.getElementById(id).hidden = !shown;
  }
}
