import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { flowRegimeLabel, formatVolume, readoutTextFor } from "./format.js";

describe("rivers readout formatters", () => {
  // flowRegimeLabel distinguishes dry, still, subcritical, critical, and supercritical regimes
  it("classifies flow regimes accurately from Froude number and depth", () => {
    assert.equal(flowRegimeLabel(0.0, 0.0), "Dry");
    assert.equal(flowRegimeLabel(0.005, 1.5), "Still lake");
    assert.equal(flowRegimeLabel(0.45, 1.0), "Subcritical (Fr < 1)");
    assert.equal(flowRegimeLabel(1.0, 0.8), "Critical (Fr ≈ 1)");
    assert.equal(flowRegimeLabel(2.8, 0.45), "Supercritical (Fr > 1)");
  });

  // formatVolume formats zero, small, and large cubic-metre totals cleanly
  it("formats water volume with scaled units", () => {
    assert.equal(formatVolume(0), "0 m³");
    assert.equal(formatVolume(-1), "0 m³");
    assert.equal(formatVolume(425.6), "425.6 m³");
    assert.equal(formatVolume(3450), "3.45 × 10³ m³");
  });

  // readoutTextFor produces formatted strings for every panel field and dashes when missing
  it("formats complete and partial readout records", () => {
    const full = readoutTextFor(
      {
        time: 4.25,
        maxDepth: 1.82,
        maxSpeed: 5.4,
        maxFroude: 2.75,
        waterVolume: 2100,
        outletDischarge: 18.4,
        wetFraction: 0.64,
      },
      0.85,
    );
    assert.equal(full.time, "4.25 s");
    assert.equal(full.depth, "1.82 m");
    assert.equal(full.speed, "5.40 m/s");
    assert.equal(full.froude, "2.75");
    assert.equal(full.regime, "Supercritical (Fr > 1)");
    assert.equal(full.volume, "2.10 × 10³ m³");
    assert.equal(full.discharge, "18.4 m³/s");
    assert.equal(full.wet, "64%");
    assert.equal(full.stepMs, "0.85 ms");

    const empty = readoutTextFor(null, null);
    assert.equal(empty.time, "–");
    assert.equal(empty.stepMs, "–");
    assert.equal(empty.regime, "Dry");
  });
});
