import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { writeReadouts } from "./readouts.js";

function makeDoc(ids) {
  const els = new Map(ids.map((id) => [id, { textContent: "", hidden: true }]));
  return {
    els,
    getElementById: (id) => els.get(id) ?? null,
  };
}

const ALL_IDS = [
  "r-max-head",
  "r-springs",
  "r-balance",
  "well-box",
  "r-well-q",
  "r-well-dd",
  "r-thiem-dd",
  "r-soil-ca",
  "r-cave-ca",
  "r-karst-yr",
  "r-karst-gain",
  "r-karst-ap",
  "r-karst-bt",
  "r-chamber-yr",
  "r-stalactite",
  "r-stalagmite",
  "r-speleo-rate",
];

describe("writeReadouts", () => {
  // Formats hydrogeology, karst breakthrough, and speleothem readouts and toggles well box visibility.
  it("writes formatted aquifer karst and speleothem telemetry", () => {
    const doc = makeDoc(ALL_IDS);
    writeReadouts(doc, {
      preset: "well",
      maxHeadM: 28.42,
      springDischargeLs: 1.75,
      springCount: 4,
      waterBalanceRelErr: 1.2e-12,
      wellLs: 10.0,
      wellDrawdownM: 1.815,
      thiemDrawdownM: 1.832,
      soilCaMmolL: 2.15,
      caveCaMmolL: 0.62,
      karstYears: 10000,
      karstFlowGain: 4520.4,
      karstMaxApertureMm: 360.0,
      karstBreakthroughYear: 6420.5,
      chamberYears: 3200,
      stalactiteCm: 48.2,
      stalagmiteCm: 36.7,
      speleothemRateMmYr: 0.1166,
    });

    assert.equal(doc.els.get("r-max-head").textContent, "28.42 m");
    assert.equal(doc.els.get("r-springs").textContent, "1.75 L/s (4 cells)");
    assert.equal(doc.els.get("well-box").hidden, false);
    assert.equal(doc.els.get("r-well-q").textContent, "10.0 L/s");
    assert.equal(doc.els.get("r-karst-gain").textContent, "4,520×");
    assert.equal(doc.els.get("r-karst-bt").textContent, "Year 6,421");
    assert.equal(doc.els.get("r-speleo-rate").textContent, "0.117 mm/yr");
  });

  // Hides well box outside well preset, shows pre-breakthrough label, and ignores null input.
  it("hides well box for hillside preset and handles pre-breakthrough or null readouts", () => {
    const doc = makeDoc(ALL_IDS);
    writeReadouts(doc, null);
    assert.equal(doc.els.get("r-max-head").textContent, "");

    writeReadouts(doc, {
      preset: "hillside",
      maxHeadM: 22.1,
      springDischargeLs: 3.4,
      springCount: 7,
      waterBalanceRelErr: 2.0e-13,
      wellLs: 0,
      wellDrawdownM: 0,
      thiemDrawdownM: 0,
      soilCaMmolL: 2.3,
      caveCaMmolL: 0.6,
      karstYears: 500,
      karstFlowGain: 12.4,
      karstMaxApertureMm: 0.8,
      karstBreakthroughYear: null,
      chamberYears: 1000,
      stalactiteCm: 10.5,
      stalagmiteCm: 9.2,
      speleothemRateMmYr: 0.105,
    });

    assert.equal(doc.els.get("well-box").hidden, true);
    assert.equal(doc.els.get("r-karst-gain").textContent, "12.4×");
    assert.equal(doc.els.get("r-karst-bt").textContent, "Pre-breakthrough");
  });
});
