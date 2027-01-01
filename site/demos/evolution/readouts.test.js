import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatClineWidthLabel, writeReadouts } from "./readouts.js";

function makeMockDoc(ids) {
  const map = new Map();
  for (const id of ids) {
    map.set(id, { id, textContent: "", hidden: false });
  }
  return {
    map,
    getElementById: (id) => map.get(id) ?? null,
  };
}

describe("writeReadouts", () => {
  // Formats population-genetics, camouflage, drift, and cline metrics into sidebar fields.
  it("populates formatted readouts and toggles preset detail boxes", () => {
    const ids = [
      "r-year",
      "r-soot",
      "r-allele-p",
      "r-melanic",
      "r-hw",
      "r-surv-typ",
      "r-surv-carb",
      "r-sel-s",
      "r-kimura",
      "drift-box",
      "r-drift-n",
      "r-drift-fixed",
      "r-drift-time",
      "r-drift-counts",
      "cline-box",
      "r-cline-width",
      "r-cline-sigma",
    ];
    const doc = makeMockDoc(ids);
    writeReadouts(doc, {
      preset: "drift-lab",
      year: 1850,
      generation: 120,
      soot: 0.49,
      barkLightness: 0.28,
      alleleP: 0.5,
      melanic: 0.5,
      hwAA: 0.25,
      hwAa: 0.5,
      hwaa: 0.25,
      survivalTypica: 1.0,
      survivalCarbonaria: 1.0,
      selectionS: 0.0,
      kimuraU: 0.01,
      n: 50,
      neutralFixProb: 0.01,
      driftFixedFrac: 0.011,
      driftMeanFixTime: 198,
      neutralFixTime: 200,
      driftFixedCount: 40,
      driftLostCount: 38,
      driftPolyCount: 122,
      clineWidth: 6.4,
      clineSigma: 0.35,
    });

    assert.equal(doc.map.get("r-year").textContent, "1850 (gen 120)");
    assert.equal(doc.map.get("r-melanic").textContent, "50.0%");
    assert.equal(doc.map.get("drift-box").hidden, false);
    assert.equal(doc.map.get("cline-box").hidden, true);
    assert.ok(doc.map.get("r-drift-time").textContent.includes("198 gen"));

    writeReadouts(doc, null);
  });

  // Formats measured cline width beside Nagylaki theoretical width when available and falls back cleanly otherwise.
  it("formats cline width with Nagylaki theory and handles missing theory width", () => {
    assert.equal(
      formatClineWidthLabel(13.87, 13.856406),
      "width 13.9 demes (theory √(3m/s) = 13.86)",
    );
    assert.equal(formatClineWidthLabel(6.4, null), "6.4 demes");
    assert.equal(formatClineWidthLabel(6.4, Number.NaN, "Width w = "), "Width w = 6.4 demes");

    const doc = makeMockDoc(["cline-box", "r-cline-width", "r-cline-sigma"]);
    writeReadouts(doc, {
      preset: "cline",
      year: 1848,
      generation: 80,
      soot: 0.5,
      barkLightness: 0.28,
      alleleP: 0.5,
      melanic: 0.5,
      hwAA: 0.25,
      hwAa: 0.5,
      hwaa: 0.25,
      survivalTypica: 0.9,
      survivalCarbonaria: 0.9,
      selectionS: 0.0,
      kimuraU: 0.01,
      n: 500,
      neutralFixProb: 0.001,
      driftFixedFrac: 0.0,
      driftMeanFixTime: null,
      neutralFixTime: 2000,
      driftFixedCount: 0,
      driftLostCount: 0,
      driftPolyCount: 200,
      clineWidth: 13.87,
      clineTheoryWidth: 13.856406,
      clineSigma: 0.5657,
    });
    assert.equal(doc.map.get("cline-box").hidden, false);
    assert.equal(
      doc.map.get("r-cline-width").textContent,
      "width 13.9 demes (theory √(3m/s) = 13.86)",
    );
  });
});
