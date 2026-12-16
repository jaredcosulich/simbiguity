import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { writeReadouts } from "./readouts.js";

function makeReadoutDoc() {
  const ids = [
    "r-kp", "r-e0", "r-oval", "r-power",
    "r-peak-green", "r-peak-red", "r-peak-violet", "r-sep",
    "r-lshell", "r-losscone", "r-beq", "r-drift",
    "dipole-box", "r-bounces", "r-precip",
  ];
  const els = new Map(ids.map((id) => [id, { textContent: "", hidden: true }]));
  return { els, getElementById: (id) => els.get(id) ?? null };
}

describe("writeReadouts", () => {
  // Populates geomagnetic, spectral, and Boris dipole metrics and reveals live bottle counters in dipole mode.
  it("writes telemetry readouts and reveals dipole box in dipole preset", () => {
    const doc = makeReadoutDoc();
    writeReadouts(doc, {
      preset: "dipole",
      kp: 4.0,
      energyKev: 5.0,
      ovalLatDeg: 62.1,
      powerGw: 54.2,
      peakGreenKm: 121.0,
      peakRedKm: 263.0,
      peakVioletKm: 109.0,
      redAboveGreenKm: 142.0,
      lShell: 4.58,
      lossConeDeg: 4.62,
      bEqNt: 325.4,
      energyDrift: 2.0e-15,
      mirrorBounces: 14,
      precipitations: 5,
    });

    assert.equal(doc.els.get("r-kp").textContent, "Kp 4.0");
    assert.equal(doc.els.get("r-e0").textContent, "5.00 keV");
    assert.equal(doc.els.get("r-oval").textContent, "62.1° N/S");
    assert.equal(doc.els.get("r-power").textContent, "54 GW");
    assert.equal(doc.els.get("r-peak-green").textContent, "121 km");
    assert.equal(doc.els.get("r-peak-red").textContent, "263 km");
    assert.equal(doc.els.get("r-peak-violet").textContent, "109 km");
    assert.equal(doc.els.get("r-sep").textContent, "+142 km");
    assert.equal(doc.els.get("r-lshell").textContent, "L = 4.58");
    assert.equal(doc.els.get("r-losscone").textContent, "4.62°");
    assert.equal(doc.els.get("r-beq").textContent, "325 nT");
    assert.equal(doc.els.get("r-drift").textContent, "< 1e-13");
    assert.equal(doc.els.get("dipole-box").hidden, false);
    assert.equal(doc.els.get("r-bounces").textContent, "14");
    assert.equal(doc.els.get("r-precip").textContent, "5");
  });

  // Hides dipole-only counters on fjord presets, formats larger drift in scientific notation, and ignores null input.
  it("hides dipole box on fjord presets and handles null input", () => {
    const doc = makeReadoutDoc();
    assert.doesNotThrow(() => writeReadouts(doc, null));
    writeReadouts(doc, {
      preset: "quiet",
      kp: 2.0,
      energyKev: 2.4,
      ovalLatDeg: 64.8,
      powerGw: 18.0,
      peakGreenKm: 124.0,
      peakRedKm: 267.0,
      peakVioletKm: 112.0,
      redAboveGreenKm: 143.0,
      lShell: 5.51,
      lossConeDeg: 3.55,
      bEqNt: 186.0,
      energyDrift: 4.2e-12,
      mirrorBounces: 0,
      precipitations: 0,
    });

    assert.equal(doc.els.get("dipole-box").hidden, true);
    assert.equal(doc.els.get("r-drift").textContent, "4.2e-12");
  });
});
