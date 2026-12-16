import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { formatRegime, writeReadouts } from "./readouts.js";

function makeFakeDoc(ids) {
  const map = new Map();
  for (const id of ids) {
    map.set(id, { textContent: "" });
  }
  return {
    getElementById: (id) => map.get(id) ?? null,
    map,
  };
}

describe("formatRegime", () => {
  // Verifies formatRegime prints breaker label alongside two-decimal Iribarren number and guards missing input
  test("formats regime label and Iribarren number with sensible fallback", () => {
    assert.equal(formatRegime(0.842, "Plunging"), "Plunging (ξ₀ = 0.84)");
    assert.equal(formatRegime(0.28, "Spilling"), "Spilling (ξ₀ = 0.28)");
    assert.equal(formatRegime(Number.NaN, ""), "Plunging (ξ₀ = 0.00)");
  });
});

describe("writeReadouts", () => {
  // Verifies writeReadouts populates every telemetry element and formats unbroken waves gracefully
  test("writes all six surf telemetry fields and handles unbroken onset and null input", () => {
    const doc = makeFakeDoc(["r-regime", "r-break", "r-setup", "r-rip", "r-longshore", "r-foam"]);
    writeReadouts(doc, null);
    assert.equal(doc.map.get("r-regime").textContent, "");

    writeReadouts(doc, {
      iribarren: 0.84,
      breakerLabel: "Plunging",
      breakingDepth: 2.1,
      breakingHeight: 1.64,
      breakingRatio: 0.78,
      maxSetup: 0.24,
      maxRipSpeed: 1.19,
      maxLongshoreSpeed: 0.62,
      meanFoam: 0.345,
    });
    assert.equal(doc.map.get("r-regime").textContent, "Plunging (ξ₀ = 0.84)");
    assert.equal(doc.map.get("r-break").textContent, "H = 1.64 m at h = 2.10 m (0.78)");
    assert.equal(doc.map.get("r-setup").textContent, "+0.24 m");
    assert.equal(doc.map.get("r-rip").textContent, "1.19 m/s offshore");
    assert.equal(doc.map.get("r-longshore").textContent, "0.62 m/s");
    assert.equal(doc.map.get("r-foam").textContent, "35%");

    writeReadouts(doc, { breakingDepth: 0 });
    assert.equal(doc.map.get("r-break").textContent, "Unbroken");
  });
});
