import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { readoutText, writeReadouts } from "./readouts.js";

describe("readoutText", () => {
  // Formats positive and negative buoy heave, wave metrics and foam percentage.
  it("formats all six ocean readout strings with units and signs", () => {
    const map = readoutText({
      windSpeed: () => 9.0,
      significantHeight: () => 2.14,
      dominantWavelength: () => 99.9,
      phaseSpeed: () => 12.48,
      foamCoverage: () => 0.125,
      buoyHeight: () => 0.34,
      buoyTiltDeg: () => 8.2,
    });
    assert.equal(map["r-wind"], "9.0 m/s · Force 5 (Fresh breeze)");
    assert.equal(map["r-hs"], "2.14 m");
    assert.equal(map["r-lambda"], "99.9 m");
    assert.equal(map["r-speed"], "12.48 m/s");
    assert.equal(map["r-foam"], "12.5%");
    assert.equal(map["r-buoy"], "+0.34 m · 8.2°");
  });

  // Negative buoy elevation renders with a minus sign and no leading plus.
  it("omits leading plus sign when buoy elevation is negative", () => {
    const map = readoutText({
      windSpeed: () => 3.2,
      significantHeight: () => 0.25,
      dominantWavelength: () => 12.0,
      phaseSpeed: () => 4.43,
      foamCoverage: () => 0,
      buoyHeight: () => -0.18,
      buoyTiltDeg: () => 1.4,
    });
    assert.equal(map["r-buoy"], "-0.18 m · 1.4°");
  });
});

describe("writeReadouts", () => {
  // Writes every present id to textContent and skips missing DOM nodes safely.
  it("updates existing elements and ignores missing ids", () => {
    const nodes = { "r-wind": { textContent: "" }, "r-hs": { textContent: "" } };
    const doc = { getElementById: (id) => nodes[id] ?? null };
    writeReadouts(doc, { "r-wind": "9.0 m/s", "r-hs": "2.14 m", "r-missing": "ignored" });
    assert.equal(nodes["r-wind"].textContent, "9.0 m/s");
    assert.equal(nodes["r-hs"].textContent, "2.14 m");
  });
});
