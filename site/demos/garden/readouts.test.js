import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { toSrgbCss, writeReadouts } from "./readouts.js";

describe("toSrgbCss", () => {
  // Encodes linear RGB channels into clamped CSS sRGB strings across dark, mid, and bright inputs.
  it("converts linear rgb to srgb css and clamps out-of-range values", () => {
    assert.equal(toSrgbCss([0, 0, 0]), "rgb(0, 0, 0)");
    assert.equal(toSrgbCss([1, 1, 1]), "rgb(255, 255, 255)");
    assert.equal(toSrgbCss([-0.5, 0.25, 2.0]), "rgb(0, 137, 255)");
  });
});

describe("writeReadouts", () => {
  // Populates every botanical and foliar optics readout element plus colour swatches from readout JSON.
  it("writes formatted metrics and leaf colour swatches into the document", () => {
    const els = new Map();
    const doc = {
      getElementById: (id) => {
        if (!els.has(id)) els.set(id, { textContent: "", style: {} });
        return els.get(id);
      },
    };
    writeReadouts(doc, {
      speciesName: "Silver birch",
      ageYears: 36,
      heightM: 12.345,
      crownWidthM: 6.789,
      aspectRatio: 1.82,
      trunkRadiusCm: 18.4,
      branchCount: 210,
      leafCount: 1234,
      pipeResidual: 8.7e-19,
      dayOfYear: 286,
      temperatureC: 10.0,
      chlA: 6.2,
      chlB: 2.1,
      carotenoid: 11.4,
      anthocyanin: 0.4,
      peakNm: 575.4,
      transmissionDiffuse: 0.48,
      sunElevationDeg: 27.6,
      sunAzimuthDeg: 215.2,
      reflectanceRgb: [0.6, 0.45, 0.05],
      transmittanceRgb: [0.5, 0.35, 0.02],
    });

    assert.equal(els.get("r-species").textContent, "Silver birch");
    assert.equal(els.get("r-age").textContent, "36 yr");
    assert.equal(els.get("r-height").textContent, "12.35 m");
    assert.equal(els.get("r-width").textContent, "6.79 m");
    assert.equal(els.get("r-aspect").textContent, "1.82×");
    assert.equal(els.get("r-trunk").textContent, "18.4 cm");
    assert.equal(els.get("r-branches").textContent, "210");
    assert.equal(els.get("r-leaves").textContent, "1,234");
    assert.equal(els.get("r-peak").textContent, "575 nm");
    assert.equal(els.get("r-td").textContent, "48%");
    assert.match(els.get("leaf-refl-swatch").style.background, /^rgb\(/);
    assert.match(els.get("leaf-trans-swatch").style.background, /^rgb\(/);
  });
});
