import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { renderReadouts } from "./readouts.js";

function makeDoc() {
  const ids = [
    "r-time",
    "r-r0",
    "r-hit",
    "r-final",
    "r-peak-s",
    "r-si",
    "r-rv",
    "r-peak",
    "r-graph",
    "cmp-section",
    "cmp-heading",
    "cmp-row1-label",
    "cmp-row2-label",
    "cmp-row3-label",
    "r-cmp-1",
    "r-cmp-2",
    "r-cmp-3",
  ];
  const map = new Map(ids.map((id) => [id, { textContent: "", hidden: false }]));
  return {
    map,
    getElementById(id) {
      return map.get(id) ?? null;
    },
  };
}

function sampleSnap() {
  return {
    readouts: {
      time: 24.0,
      r0: 2.5,
      effectiveR: 0.72,
      herdImmunityThreshold: 0.6,
      analyticalFinalSize: 0.893,
      odeSPeakRatio: 1.0,
      susceptible: 22,
      infected: 12,
      recovered: 116,
      vaccinated: 30,
      peakInfected: 38,
      totalEverInfected: 128,
      meanDegree: 13.8,
      clustering: 0.09,
      cmpPeakInfected: 64,
      cmpTotalEverInfected: 42,
      ensembleFizzles: 5,
      ensembleOutbreaks: 7,
      population: 150,
    },
  };
}

describe("renderReadouts", () => {
  // Formats primary metrics and hides comparison box in well-mixed mode.
  it("formats well-mixed readouts and hides comparison section", () => {
    const doc = makeDoc();
    renderReadouts(doc, sampleSnap(), { scene: "well-mixed", strategy: "targeted" });
    assert.equal(doc.map.get("r-time").textContent, "24.0 d");
    assert.equal(doc.map.get("r-hit").textContent, "60.0%");
    assert.equal(doc.map.get("r-peak-s").textContent, "1.000×");
    assert.equal(doc.map.get("cmp-section").hidden, true);
  });

  // Populates comparison ratios and labels for vaccination, distancing, and fizzle scenes.
  it("renders comparison telemetry for vaccination distancing and fizzle scenes", () => {
    const doc = makeDoc();
    renderReadouts(doc, sampleSnap(), { scene: "vaccination", strategy: "ring" });
    assert.equal(doc.map.get("cmp-section").hidden, false);
    assert.match(doc.map.get("cmp-row2-label").textContent, /Ring/);
    assert.equal(doc.map.get("r-cmp-3").textContent, "0.33×");

    renderReadouts(doc, sampleSnap(), { scene: "distancing", strategy: "targeted" });
    assert.equal(doc.map.get("cmp-section").hidden, false);
    assert.match(doc.map.get("r-cmp-3").textContent, /^−41%/);

    renderReadouts(doc, sampleSnap(), { scene: "fizzle", strategy: "targeted" });
    assert.equal(doc.map.get("cmp-section").hidden, false);
    assert.equal(doc.map.get("r-cmp-1").textContent, "5 / 12");
    assert.equal(doc.map.get("r-cmp-3").textContent, "41.7%");
  });
});
