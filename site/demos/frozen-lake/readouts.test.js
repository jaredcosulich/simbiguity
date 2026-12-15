import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { writeReadouts } from "./readouts.js";

function makeDoc() {
  const els = new Map();
  const ids = [
    "r-days",
    "r-fdd",
    "r-tf",
    "r-tsurf",
    "r-tbed",
    "r-total-ice",
    "r-black-ice",
    "r-snow-ice",
    "r-refs",
    "r-snow",
    "r-snow-eq",
    "r-freeboard",
    "r-flood-thresh",
    "r-eff-ice",
    "r-safe-kg",
    "r-load-class",
    "r-disclaimer",
    "badge-walker",
    "badge-sled",
    "badge-car",
    "polar-box",
    "r-ice-sal",
    "r-brine-vol",
    "r-brine-rej",
    "r-leads",
    "r-ridge",
  ];
  for (const id of ids) {
    els.set(id, { textContent: "", hidden: false, dataset: {} });
  }
  return { getElementById: (id) => els.get(id) ?? null, els };
}

describe("writeReadouts", () => {
  // Populates freshwater telemetry, Gold safe/unsafe badges, and hides the polar section.
  it("writes freshwater lake readouts Gold badges and hides polar box", () => {
    const doc = makeDoc();
    writeReadouts(doc, {
      days: 10,
      fdd: 100,
      freezingPointC: 0.0,
      surfaceTempC: 0.02,
      bedTempC: 3.98,
      totalIceCm: 20.0,
      blackIceCm: 20.0,
      snowIceCm: 0.0,
      stefanCm: 35.2,
      andersonCm: 23.5,
      snowDepthCm: 0.0,
      snowEquivIceM: 0.0,
      freeboardCm: 1.7,
      flooded: false,
      floodThresholdCm: 5.5,
      effectiveIceCm: 20.0,
      goldSafeKg: 1400,
      loadClass: "Passenger car",
      disclaimer: "Educational physics model — not safety advice.",
      walkerSafe: true,
      snowmobileSafe: true,
      carSafe: true,
      isPolar: false,
      salinityPsu: 0.0,
      iceSalinityPsu: 0.0,
      brineVolumePpt: 0.0,
      brinePermeable: false,
      brineRejectedGM2: 0.0,
      openWaterPct: 0.0,
      maxRidgeM: 0.0,
    });

    assert.equal(doc.getElementById("r-safe-kg").textContent, "1,400 kg");
    assert.equal(doc.getElementById("badge-car").dataset.status, "safe");
    assert.equal(doc.getElementById("polar-box").hidden, true);
  });

  // Displays polar sea brine permeability and ridge/lead metrics when in polar mode.
  it("shows polar sea brine permeability and flooding indicator when active", () => {
    const doc = makeDoc();
    writeReadouts(doc, {
      days: 5,
      fdd: 80,
      freezingPointC: -1.92,
      surfaceTempC: -1.91,
      bedTempC: -1.75,
      totalIceCm: 16.0,
      blackIceCm: 12.0,
      snowIceCm: 4.0,
      stefanCm: 31.4,
      andersonCm: 21.0,
      snowDepthCm: 12.0,
      snowEquivIceM: 1.32,
      freeboardCm: -0.8,
      flooded: true,
      floodThresholdCm: 4.4,
      effectiveIceCm: 14.0,
      goldSafeKg: 686,
      loadClass: "Snowmobile",
      disclaimer: "Educational model.",
      walkerSafe: true,
      snowmobileSafe: true,
      carSafe: false,
      isPolar: true,
      salinityPsu: 35.0,
      iceSalinityPsu: 5.2,
      brineVolumePpt: 55.4,
      brinePermeable: true,
      brineRejectedGM2: 3200,
      openWaterPct: 14.5,
      maxRidgeM: 1.42,
    });

    assert.equal(doc.getElementById("polar-box").hidden, false);
    assert.equal(doc.getElementById("badge-car").dataset.status, "unsafe");
    assert.match(doc.getElementById("r-freeboard").textContent, /flooding!/);
    assert.match(doc.getElementById("r-brine-vol").textContent, /permeable/);
    assert.equal(doc.getElementById("r-ridge").textContent, "1.42 m");
  });

  // Safely ignores null or missing readouts without throwing.
  it("ignores null readouts without modifying elements", () => {
    const doc = makeDoc();
    writeReadouts(doc, null);
    assert.equal(doc.getElementById("r-days").textContent, "");
  });
});
