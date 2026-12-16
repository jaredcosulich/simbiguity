import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { writeReadouts } from "./readouts.js";

function makeFakeDoc() {
  const ids = [
    "val-category",
    "val-pressure",
    "val-vmax",
    "val-pi",
    "val-rmax",
    "val-eyewind",
    "val-coriolis",
    "val-sst",
    "val-outflow",
    "val-status",
    "val-surge-total",
    "val-surge-ib",
    "val-surge-wind",
    "val-surge-townwind",
  ];
  const map = new Map(ids.map((id) => [id, { textContent: "" }]));
  return { map, getElementById: (id) => map.get(id) ?? null };
}

describe("writeReadouts", () => {
  // Formats Northern Hemisphere open-ocean storm readouts and positive surge values into DOM rows.
  it("writes formatted storm dynamics and surge rows for open sea", () => {
    const doc = makeFakeDoc();
    writeReadouts(doc, {
      category: "Category 4",
      centralPressureHpa: 942.5,
      vmaxMs: 63.0,
      vmaxKt: 122.5,
      potentialIntensityMs: 68.4,
      potentialIntensityKt: 133.0,
      rmaxKm: 42.0,
      eyeWindMs: 1.4,
      coriolisF: 4.988e-5,
      sstC: 29.0,
      enthalpyDk: 10500.0,
      outflowC: -55.3,
      overLand: false,
      hoursOverLand: 0.0,
      elapsedHours: 6.0,
      surgeTotalM: 4.23,
      surgeInverseBarometerM: 0.5,
      surgeWindSetupM: 3.73,
      surgeTownWindMs: 50.0,
    });

    assert.equal(doc.map.get("val-category").textContent, "Category 4");
    assert.equal(doc.map.get("val-pressure").textContent, "942.5 hPa");
    assert.match(doc.map.get("val-coriolis").textContent, /CCW \(NH\)/);
    assert.match(doc.map.get("val-status").textContent, /^Over warm sea/);
    assert.equal(doc.map.get("val-surge-wind").textContent, "+3.73 m");
  });

  // Handles equator zero-Coriolis, Southern Hemisphere clockwise, landfall status, and null inputs safely.
  it("formats equator clockwise and landfall variants without throwing on null", () => {
    assert.doesNotThrow(() => writeReadouts(null, null));

    const doc = makeFakeDoc();
    writeReadouts(doc, {
      category: "Tropical Storm",
      centralPressureHpa: 998.0,
      vmaxMs: 24.0,
      vmaxKt: 46.7,
      potentialIntensityMs: 0.0,
      potentialIntensityKt: 0.0,
      rmaxKm: 50.0,
      eyeWindMs: 0.5,
      coriolisF: 0.0,
      sstC: 29.0,
      enthalpyDk: 9800.0,
      outflowC: -55.0,
      overLand: true,
      hoursOverLand: 12.5,
      elapsedHours: 18.0,
      surgeTotalM: 0.1,
      surgeInverseBarometerM: 0.12,
      surgeWindSetupM: -0.05,
      surgeTownWindMs: 14.0,
    });
    assert.match(doc.map.get("val-coriolis").textContent, /no spin-up/);
    assert.match(doc.map.get("val-status").textContent, /^Over land \(12\.5 h\)/);
    assert.equal(doc.map.get("val-surge-wind").textContent, "-0.05 m");

    writeReadouts(doc, {
      category: "Category 4",
      centralPressureHpa: 945.0,
      vmaxMs: 62.0,
      vmaxKt: 120.5,
      potentialIntensityMs: 65.0,
      potentialIntensityKt: 126.3,
      rmaxKm: 42.0,
      eyeWindMs: 1.2,
      coriolisF: -4.988e-5,
      sstC: 29.0,
      enthalpyDk: 10500.0,
      outflowC: -55.3,
      overLand: false,
      hoursOverLand: 0.0,
      elapsedHours: 0.0,
      surgeTotalM: 0.0,
      surgeInverseBarometerM: 0.0,
      surgeWindSetupM: 0.0,
      surgeTownWindMs: 10.0,
    });
    assert.match(doc.map.get("val-coriolis").textContent, /CW \(SH\)/);
  });
});
