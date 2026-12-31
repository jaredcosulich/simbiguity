import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatPositionWithDelta, formatSpeedPair, writeReadouts } from "./readouts.js";

function makeDoc(ids) {
  const map = new Map(ids.map((id) => [id, { textContent: "" }]));
  return {
    getElementById: (id) => map.get(id) ?? null,
    text: (id) => map.get(id)?.textContent,
  };
}

const READOUT_IDS = [
  "r-time",
  "r-speed",
  "r-impact",
  "r-front",
  "r-com",
  "r-block",
  "r-com-speed",
  "r-status",
  "r-powder-h",
  "r-powder-opt",
  "r-vol",
  "r-entrain",
  "r-terminal",
  "r-fs",
  "r-berms",
  "r-chalets",
];

describe("writeReadouts", () => {
  // Formats active dry-snow avalanche readouts including powder plume, volume, and safe village status.
  it("formats active dry-snow telemetry with powder cloud and safe chalets", () => {
    const doc = makeDoc(READOUT_IDS);
    writeReadouts(doc, {
      elapsedS: 11.5,
      peakSpeedMps: 27.4,
      peakImpactKpa: 105.1,
      frontDistanceM: 342.4,
      centerOfMassXM: 162.8,
      centerOfMassSpeedMps: 14.2,
      blockPredictedXM: 165.4,
      blockPredictedSpeedMps: 15.1,
      initialCenterXM: 92.0,
      isArrested: false,
      powderPeakHeightM: 42.6,
      powderPeakOptical: 0.78,
      totalVolumeM3: 18420,
      entrainedVolumeM3: 4120,
      analyticTerminalMps: 52.3,
      crownFactorOfSafety: 0.72,
      bermCount: 1,
      chaletsHit: 0,
      chaletMaxImpactKpa: 0.0,
    });

    assert.equal(doc.text("r-time"), "11.5 s");
    assert.equal(doc.text("r-speed"), "27.4 m/s");
    assert.equal(doc.text("r-impact"), "105.1 kPa");
    assert.equal(doc.text("r-front"), "342 m");
    assert.equal(doc.text("r-com"), "162.8 m (Δ 70.8 m)");
    assert.equal(doc.text("r-block"), "165.4 m (Δ 73.4 m)");
    assert.equal(doc.text("r-com-speed"), "14.2 / 15.1 m/s");
    assert.equal(doc.text("r-status"), "Flowing");
    assert.equal(doc.text("r-powder-h"), "42.6 m");
    assert.equal(doc.text("r-powder-opt"), "78%");
    assert.equal(doc.text("r-vol"), "18,420 m³");
    assert.equal(doc.text("r-entrain"), "+4,120 m³");
    assert.equal(doc.text("r-terminal"), "52.3 m/s");
    assert.equal(doc.text("r-fs"), "0.72");
    assert.equal(doc.text("r-berms"), "1");
    assert.equal(doc.text("r-chalets"), "0 / 5 (Safe)");
  });

  // Formats arrested flow without powder cloud, chalet impact pressure, and ignores null readouts.
  it("formats arrested flow without powder cloud and impacted chalets", () => {
    const doc = makeDoc(READOUT_IDS);
    writeReadouts(doc, null);
    assert.equal(doc.text("r-time"), "");

    writeReadouts(doc, {
      elapsedS: 24.0,
      peakSpeedMps: 0.0,
      peakImpactKpa: 0.0,
      frontDistanceM: 210.0,
      isArrested: true,
      powderPeakHeightM: 0.0,
      powderPeakOptical: 0.0,
      totalVolumeM3: 9500,
      entrainedVolumeM3: 0,
      analyticTerminalMps: 26.8,
      crownFactorOfSafety: 1.15,
      bermCount: 0,
      chaletsHit: 2,
      chaletMaxImpactKpa: 38.4,
    });

    assert.equal(doc.text("r-status"), "Arrested (stick-stop)");
    assert.equal(doc.text("r-com"), "–");
    assert.equal(doc.text("r-block"), "–");
    assert.equal(doc.text("r-com-speed"), "–");
    assert.equal(doc.text("r-powder-h"), "None");
    assert.equal(doc.text("r-powder-opt"), "0%");
    assert.equal(doc.text("r-chalets"), "2 / 5 (38 kPa)");
  });

  // Verifies position-delta and speed-pair helpers handle missing origins and non-finite values.
  it("formats centre of mass position and speed helpers across edge cases", () => {
    assert.equal(formatPositionWithDelta(118.84, 100.0), "118.8 m (Δ 18.8 m)");
    assert.equal(formatPositionWithDelta(118.84, undefined), "118.8 m");
    assert.equal(formatPositionWithDelta(Number.NaN, 100.0), "–");
    assert.equal(formatSpeedPair(9.42, 9.42), "9.4 / 9.4 m/s");
    assert.equal(formatSpeedPair(9.42, undefined), "–");
    assert.equal(formatSpeedPair(Number.POSITIVE_INFINITY, 1.0), "–");
  });
});
