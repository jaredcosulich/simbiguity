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

  // Populates wind, modal frequencies, branch bend, sapling bend comparison, and grass meadow readouts when present.
  it("formats wind sway frequencies bend comparison and grass meadow readouts", () => {
    const els = new Map();
    const doc = {
      getElementById: (id) => {
        if (!els.has(id)) els.set(id, { textContent: "", style: {} });
        return els.get(id);
      },
    };
    const base = {
      speciesName: "Oak",
      ageYears: 50,
      heightM: 11.4,
      crownWidthM: 8.5,
      aspectRatio: 1.34,
      trunkRadiusCm: 22.0,
      branchCount: 300,
      leafCount: 4000,
      pipeResidual: 0,
      dayOfYear: 195,
      temperatureC: 16,
      chlA: 35,
      chlB: 10,
      carotenoid: 8,
      anthocyanin: 0,
      peakNm: 550,
      transmissionDiffuse: 0.4,
      sunElevationDeg: 40,
      sunAzimuthDeg: 200,
      reflectanceRgb: [0.1, 0.3, 0.05],
      transmittanceRgb: [0.08, 0.25, 0.04],
    };

    writeReadouts(doc, {
      ...base,
      windSpeedMs: 0,
      gustSpeedMs: 0,
      trunkFreqHz: 0.42,
      twigFreqHz: 4.18,
      maxBendDeg: 0,
      saplingBendDeg: null,
      grassMeanBend: 0,
      grassWaveSpeedMs: 0,
    });
    assert.equal(els.get("r-wind").textContent, "0.0 m/s (still)");
    assert.equal(els.get("r-modes").textContent, "0.42 Hz / 4.18 Hz");
    assert.equal(els.get("r-bend").textContent, "0.0°");
    assert.equal(els.get("r-grass").textContent, "0% bend · 0.0 m/s");

    writeReadouts(doc, {
      ...base,
      windSpeedMs: 24,
      gustSpeedMs: 5.2,
      trunkFreqHz: 0.42,
      twigFreqHz: 4.18,
      maxBendDeg: 1.8,
      saplingBendDeg: 42.5,
      grassMeanBend: 0.88,
      grassWaveSpeedMs: 24,
    });
    assert.equal(els.get("r-wind").textContent, "24.0 m/s (gust +5.2)");
    assert.equal(els.get("r-bend").textContent, "oak 1.8° · sapling 42.5°");
    assert.equal(els.get("r-grass").textContent, "88% bend · 24.0 m/s");

    writeReadouts(doc, {
      ...base,
      rootDays: 55,
      rootTotalLengthM: 1.84,
      taprootLengthM: 0.55,
      rootMaxDepthM: 0.54,
      rootCentroidShiftCm: 11.2,
      soilPotentialMpa: -1.72,
      uptakeLDay: 0,
      demandLDay: 0.2,
      uptakeFraction: 0,
      wiltingFraction: 1.0,
    });
    assert.equal(els.get("r-root-len").textContent, "1.84 m (55 d)");
    assert.equal(els.get("r-taproot").textContent, "0.55 m · depth 0.54 m");
    assert.equal(els.get("r-hydro").textContent, "+11.2 cm");
    assert.equal(els.get("r-soil-psi").textContent, "-1.72 MPa");
    assert.equal(els.get("r-uptake").textContent, "0.0 / 0.2 L/d (0%)");
    assert.equal(els.get("r-wilt").textContent, "Wilted (uptake stopped)");
  });

  // Populates falling leaf batch, drift, samara descent, and single-drop probe summary readouts.
  it("formats falling leaf samara and probe summary readouts", () => {
    const els = new Map();
    const doc = {
      getElementById: (id) => {
        if (!els.has(id)) els.set(id, { textContent: "", style: {} });
        return els.get(id);
      },
    };
    const base = {
      speciesName: "Maple",
      ageYears: 30,
      heightM: 10.0,
      crownWidthM: 7.0,
      aspectRatio: 1.43,
      trunkRadiusCm: 16.0,
      branchCount: 220,
      leafCount: 2400,
      pipeResidual: 0,
      dayOfYear: 292,
      temperatureC: 7.5,
      chlA: 10,
      chlB: 4,
      carotenoid: 10,
      anthocyanin: 12,
      peakNm: 620,
      transmissionDiffuse: 0.45,
      sunElevationDeg: 24,
      sunAzimuthDeg: 220,
      reflectanceRgb: [0.7, 0.2, 0.1],
      transmittanceRgb: [0.6, 0.15, 0.08],
      fallActive: true,
      fallLeafCount: 76,
      fallSamaraCount: 34,
      fallAirborne: 90,
      fallMeanDriftM: 3.45,
      fallBallisticM: 28.4,
      fallSamaraDescentMs: 1.04,
      probeKind: "compare",
      probeRegime: "flutter",
      probeIStar: 0.14,
      probeDescentMs: 0.85,
      probeDriftM: 0.2,
      probeRevolutions: 0.1,
      compareRegime: "tumble",
      compareIStar: 1.52,
      compareRevolutions: 4.3,
    };
    writeReadouts(doc, base);
    assert.equal(els.get("r-fall-batch").textContent, "76 leaves · 34 samaras (90 aloft)");
    assert.equal(els.get("r-fall-drift").textContent, "3.45 m · ballistic 28.4 m");
    assert.equal(els.get("r-samara-vt").textContent, "1.04 m/s");
    assert.match(els.get("r-probe-summary").textContent, /flutter.*tumble/);

    writeReadouts(doc, { ...base, probeKind: "samara", probeDescentMs: 1.05, probeRevolutions: 9.2, probeDriftM: 6.4 });
    assert.match(els.get("r-probe-summary").textContent, /autorotate.*1\.05 m\/s/);

    writeReadouts(doc, { ...base, probeKind: "light-leaf" });
    assert.match(els.get("r-probe-summary").textContent, /flutter.*I\*=0\.14/);
  });
});
