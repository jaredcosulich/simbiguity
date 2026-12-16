import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { writeReadouts } from "./readouts.js";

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
});
