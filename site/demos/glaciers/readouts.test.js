import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { writeReadouts } from "./readouts.js";

function makeReadoutDoc() {
  const ids = [
    "r-years", "r-ela", "r-warming", "r-grad",
    "r-maxh", "r-area", "r-vol", "r-speed", "r-sliding",
    "r-abrasion", "r-carve", "r-term-elev", "r-term-dist",
    "retreat-box", "r-retreat-start", "r-retreat-now", "r-retreat-delta",
  ];
  const els = new Map(ids.map((id) => [id, { textContent: "", hidden: true }]));
  return { els, getElementById: (id) => els.get(id) ?? null };
}

describe("writeReadouts", () => {
  // Populates glacier telemetry and reveals warming-century retreat metrics in retreat mode.
  it("writes telemetry readouts and reveals retreat summary with terminus history", () => {
    const doc = makeReadoutDoc();
    writeReadouts(doc, {
      scene: "retreat",
      elapsedYears: 240.2,
      effectiveElaM: 3080.4,
      warmingC: 2.6,
      balanceGradient: 0.0065,
      maxThicknessM: 118.4,
      glaciatedAreaKm2: 6.42,
      volumeKm3: 0.415,
      maxSpeedMYr: 34.7,
      maxSlidingMYr: 22.1,
      maxAbrasionMmYr: 4.42,
      maxCarveDepthM: 0.0,
      terminus: { xM: 3200, bedElevM: 2510 },
      terminusHistory: [
        { year: 0, xM: 5100, bedElevM: 2240 },
        { year: 100, xM: 3200, bedElevM: 2510 },
      ],
    });

    assert.equal(doc.els.get("r-years").textContent, "240 yr");
    assert.equal(doc.els.get("r-ela").textContent, "3080 m");
    assert.equal(doc.els.get("r-warming").textContent, "+2.6 °C");
    assert.equal(doc.els.get("r-grad").textContent, "6.5 mm/yr·m");
    assert.equal(doc.els.get("r-maxh").textContent, "118 m");
    assert.equal(doc.els.get("r-term-elev").textContent, "2510 m");
    assert.equal(doc.els.get("r-term-dist").textContent, "3.20 km");
    assert.equal(doc.els.get("retreat-box").hidden, false);
    assert.equal(doc.els.get("r-retreat-delta").textContent, "1.90 km up (+270 m)");
  });

  // Displays ice-free fallback copy when terminus is null and hides retreat box outside retreat mode.
  it("handles null terminus and hides retreat summary in grow mode", () => {
    const doc = makeReadoutDoc();
    writeReadouts(doc, {
      scene: "grow",
      elapsedYears: 10,
      effectiveElaM: 2820,
      warmingC: -0.5,
      balanceGradient: 0.006,
      maxThicknessM: 0,
      glaciatedAreaKm2: 0,
      volumeKm3: 0,
      maxSpeedMYr: 0,
      maxSlidingMYr: 0,
      maxAbrasionMmYr: 0,
      maxCarveDepthM: 0,
      terminus: null,
      terminusHistory: [],
    });

    assert.equal(doc.els.get("r-warming").textContent, "-0.5 °C");
    assert.equal(doc.els.get("r-term-elev").textContent, "No ice");
    assert.equal(doc.els.get("r-term-dist").textContent, "–");
    assert.equal(doc.els.get("retreat-box").hidden, true);
  });
});
