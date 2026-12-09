// readouts.js — Formats live ocean, wave and buoy readouts for the sea demo.

import { beaufortLabel } from "./state.js";

/**
 * Formats an ocean readout snapshot into element-id -> text pairs. Pure.
 * @param {{
 *   windSpeed: () => number,
 *   significantHeight: () => number,
 *   dominantWavelength: () => number,
 *   phaseSpeed: () => number,
 *   foamCoverage: () => number,
 *   buoyHeight: () => number,
 *   buoyTiltDeg: () => number,
 * }} ocean
 */
export function readoutText(ocean) {
  const wind = ocean.windSpeed();
  const hs = ocean.significantHeight();
  const lam = ocean.dominantWavelength();
  const cp = ocean.phaseSpeed();
  const foamPct = ocean.foamCoverage() * 100;
  const buoyY = ocean.buoyHeight();
  const tilt = ocean.buoyTiltDeg();
  return {
    "r-wind": `${wind.toFixed(1)} m/s · ${beaufortLabel(wind)}`,
    "r-hs": `${hs.toFixed(2)} m`,
    "r-lambda": `${lam.toFixed(1)} m`,
    "r-speed": `${cp.toFixed(2)} m/s`,
    "r-foam": `${foamPct.toFixed(1)}%`,
    "r-buoy": `${buoyY >= 0 ? "+" : ""}${buoyY.toFixed(2)} m · ${tilt.toFixed(1)}°`,
  };
}

/** Writes formatted readout strings into matching DOM elements by id. */
export function writeReadouts(doc, map) {
  for (const [id, text] of Object.entries(map)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}
