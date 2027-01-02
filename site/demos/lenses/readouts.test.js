import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  anamorphicReadoutText,
  edgeRaysReadoutText,
  fmtDioptres,
  fmtLen,
  fmtMm,
  formatThinLensEquation,
  raindropReadoutText,
  readoutText,
  viewCopyForState,
  writeReadouts,
} from "./readouts.js";

describe("fmtMm", () => {
  // Formats positive, negative, zero, and infinite distances directly in millimetres.
  it("formats metre distances directly as millimetres", () => {
    assert.equal(fmtMm(0.004582), "4.6 mm");
    assert.equal(fmtMm(0.001171), "1.2 mm");
    assert.equal(fmtMm(-0.01), "−10.0 mm");
    assert.equal(fmtMm(0), "0.0 mm");
    assert.equal(fmtMm(Infinity), "∞");
  });
});

describe("fmtLen", () => {
  // Formats metres cleanly as mm, cm, m, or infinity with minus sign preserved.
  it("formats millimetre centimetre metre and infinite lengths", () => {
    assert.equal(fmtLen(0.004), "4.0 mm");
    assert.equal(fmtLen(0.05), "5.0 cm");
    assert.equal(fmtLen(-0.2), "−20.0 cm");
    assert.equal(fmtLen(1.5), "1.50 m");
    assert.equal(fmtLen(Infinity), "∞");
  });
});

describe("fmtDioptres", () => {
  // Formats positive, negative, zero, and non-finite optical powers in dioptres.
  it("formats signed optical powers in dioptres", () => {
    assert.equal(fmtDioptres(3), "+3.0 D");
    assert.equal(fmtDioptres(-2), "−2.0 D");
    assert.equal(fmtDioptres(0.001), "0.0 D");
    assert.equal(fmtDioptres(NaN), "0 D");
  });
});

describe("formatThinLensEquation", () => {
  // Formats real, virtual, and at-infinity thin-lens equations with filled numbers.
  it("formats virtual real and at-infinity thin lens equations", () => {
    assert.equal(
      formatThinLensEquation(0.04, -0.2, 0.05, false),
      "1/0.040 + 1/(−0.200) = 1/0.050 (25.0 − 5.0 = 20.0 D)",
    );
    assert.equal(
      formatThinLensEquation(2.0, 0.5, 0.4, false),
      "1/2.000 + 1/0.500 = 1/0.400 (0.5 + 2.0 = 2.5 D)",
    );
    assert.equal(
      formatThinLensEquation(0.05, NaN, 0.05, true),
      "1/0.050 + 0 = 1/0.050 (20.0 + 0 = 20.0 D)",
    );
  });
});

describe("readoutText", () => {
  // Formats magnifier readouts for virtual, real, and at-infinity cases.
  it("formats magnifier readouts for virtual real and infinity states", () => {
    const virt = readoutText({
      bench: "magnifier",
      objectDistanceM: 0.04,
      imageDistanceM: -0.2,
      focalLengthM: 0.05,
      magnification: 5.0,
      isReal: false,
      isInverted: false,
      atInfinity: false,
      powerDioptres: 20,
      blurM: 0,
      magRelaxed: 5,
      magNearPoint: 6,
    });
    assert.equal(virt.kind, "Virtual, upright");
    assert.equal(virt.blur, "0 mm — sharp");
    assert.match(virt.magnification, /^\+5\.00×/);

    const real = readoutText({
      bench: "magnifier",
      objectDistanceM: 0.085,
      imageDistanceM: 0.121,
      focalLengthM: 0.05,
      magnification: -1.43,
      isReal: true,
      isInverted: true,
      atInfinity: false,
      powerDioptres: 20,
      blurM: 0.015,
      magRelaxed: 5,
      magNearPoint: 6,
    });
    assert.equal(real.kind, "Real, inverted");
    assert.equal(real.blur, "15.0 mm — blurred");

    const inf = readoutText({
      bench: "magnifier",
      objectDistanceM: 0.05,
      imageDistanceM: NaN,
      focalLengthM: 0.05,
      magnification: NaN,
      isReal: false,
      isInverted: false,
      atInfinity: true,
      powerDioptres: 20,
      blurM: 0,
      magRelaxed: 5,
      magNearPoint: 6,
    });
    assert.equal(inf.kind, "At infinity (relaxed eye)");
    assert.match(inf.magnification, /5\.0× relaxed/);
  });

  // Appends the sharp focus distance range to magnifier blur readout when focusNearM is positive.
  it("appends focus range suffix when focusNearM is positive", () => {
    const base = {
      bench: "magnifier",
      objectDistanceM: 0.042,
      imageDistanceM: -0.2625,
      focalLengthM: 0.05,
      magnification: 6.25,
      isReal: false,
      isInverted: false,
      atInfinity: false,
      powerDioptres: 20,
      blurM: 0,
      magRelaxed: 5,
      magNearPoint: 6,
      focusNearM: 1 / 24,
    };
    const sharp = readoutText(base);
    assert.equal(sharp.blur, "0 mm — sharp (focus 4.2 cm–5.0 cm)");

    const tooClose = readoutText({ ...base, objectDistanceM: 0.02, blurM: 0.0061 });
    assert.equal(tooClose.blur, "6.1 mm — blurred (focus 4.2 cm–5.0 cm)");

    const zeroFocus = readoutText({ ...base, focusNearM: 0 });
    assert.equal(zeroFocus.blur, "0 mm — sharp");
  });

  // Formats spectacles readouts for reading and distance modes with and without glasses.
  it("formats reading and distance spectacles readouts", () => {
    const readingBare = readoutText({
      bench: "spectacles",
      submode: 0,
      eyePointM: 1.0,
      powerDioptres: 3.0,
      worn: false,
      blurM: 0.0002,
    });
    assert.equal(readingBare.power, "+3.0 D reading glasses");
    assert.match(readingBare.equation, /\+3\.0 D/);
    assert.match(readingBare.blur, /uncorrected/);

    const distWorn = readoutText({
      bench: "spectacles",
      submode: 1,
      eyePointM: 0.5,
      powerDioptres: -2.0,
      worn: true,
      blurM: 0,
    });
    assert.equal(distWorn.power, "−2.0 D distance glasses");
    assert.equal(distWorn.blur, "0 mm — sharp on retina");
  });

  // Formats anamorphic cylinder and cone reflection readouts.
  it("formats anamorphic cylinder and cone bench readouts", () => {
    const anam = readoutText({
      bench: "anamorphic",
      anamorphicMirror: "cylinder",
      focalLengthM: 0.04,
      eyePointM: 0.44,
      objectDistanceM: 0.14,
      magnification: 1.6,
    });
    assert.equal(anam.equation, "r = d − 2(d·n)n → table y = 0");
    assert.equal(anam.blur, "Exact specular reflection");
    assert.match(anam.magnification, /1\.60×/);

    const cone = anamorphicReadoutText({
      bench: "anamorphic",
      anamorphicMirror: "cone",
      coneHalfAngleDeg: 30,
      focalLengthM: 0.069,
      eyePointM: 0.44,
      objectDistanceM: 0.18,
      magnification: 2.9,
    });
    assert.equal(cone.equation, "r = d − 2(d·n)n → radial ring on y = 0");
    assert.match(cone.distances, /Cone α = 30°/);
    assert.match(cone.kind, /inside-out ring/);
    assert.match(cone.power, /Ring band/);
    assert.equal(cone.blur, "Exact specular reflection");
  });

  // Formats spherical-aberration edge-ray readouts in millimetres alongside Seidel predictions for all three lens forms.
  it("formats edge-ray spherical aberration readouts in millimetres for every lens form", () => {
    const flat = readoutText({
      bench: "magnifier",
      edgeRays: true,
      lensForm: "flat-first",
      focalLengthM: 0.1,
      powerDioptres: 10,
      rayHeightM: 0.01,
      lsaM: 0.004582,
      seidelLsaM: 0.0045,
      seidelCoeff: 45.0,
    });
    assert.equal(flat.equation, "LSA = 4.6 mm · Seidel 4.5 mm (h = 10.0 mm)");
    assert.equal(flat.magnification, "Seidel 45.00 m⁻¹");
    assert.match(flat.power, /flat first/);
    assert.match(flat.blur, /4\.6 mm longitudinal aberration \(Seidel 4\.5 mm\)/);

    const curved = edgeRaysReadoutText({
      lensForm: "curved-first",
      focalLengthM: 0.1,
      powerDioptres: 10,
      rayHeightM: 0.01,
      lsaM: 0.001171,
      seidelLsaM: 0.001167,
      seidelCoeff: 11.667,
    });
    assert.equal(curved.equation, "LSA = 1.2 mm · Seidel 1.2 mm (h = 10.0 mm)");
    assert.match(curved.power, /curved first/);

    const best = edgeRaysReadoutText({
      lensForm: "best-form",
      focalLengthM: 0.1,
      powerDioptres: 10,
      rayHeightM: 0.01,
      lsaM: 0.001065,
      seidelLsaM: 0.001071,
      seidelCoeff: 10.714,
    });
    assert.equal(best.equation, "LSA = 1.1 mm · Seidel 1.1 mm (h = 10.0 mm)");
    assert.match(best.power, /Best-form singlet/);
  });

  // Formats Descartes rainbow primary and secondary readouts with RGB angles and Alexander's band.
  it("formats raindrop primary and secondary rainbow readouts", () => {
    const base = {
      bench: "raindrop",
      primaryRedDeg: 42.3698,
      primaryGreenDeg: 41.7882,
      primaryBlueDeg: 41.0710,
      secondaryRedDeg: 50.3651,
      secondaryGreenDeg: 51.4136,
      secondaryBlueDeg: 52.7088,
      alexanderBandDeg: 9.6255,
      descartesPrimaryDeg: 41.7882,
      descartesSecondaryDeg: 51.4136,
      primaryImpact: 0.8598,
      secondaryImpact: 0.9499,
      textbookPrimaryDeg: 42.0297,
      primarySpreadDeg: 1.2988,
      internalReflections: 1,
    };
    const p1 = readoutText(base);
    assert.equal(p1.equation, "primary 41.79° (Descartes: 41.79°)");
    assert.match(p1.distances, /42\.4°.*41\.8°.*41\.1°/);
    assert.match(p1.power, /Alexander's band 9\.63°/);
    assert.match(p1.blur, /42\.03°/);

    const p2 = raindropReadoutText({ ...base, internalReflections: 2 });
    assert.match(p2.equation, /^secondary 51\.41° \(Descartes: 51\.41°\)/);
    assert.match(p2.kind, /colours reversed/);
  });
});

describe("viewCopyForState", () => {
  // Selects accurate titles and hints for magnifier, spectacles, anamorphic, and raindrop benches.
  it("returns bench-specific titles and hints across all four benches", () => {
    assert.match(viewCopyForState({ bench: "anamorphic", anamorphicMirror: "cylinder" }, 2).secondTitle, /cylinder/);
    assert.match(viewCopyForState({ bench: "anamorphic", anamorphicMirror: "cone" }, 2).secondTitle, /cone/);
    assert.match(viewCopyForState({ bench: "anamorphic", anamorphicMirror: "cone" }, 2).mainTitle, /ring smear/);
    const magHint = viewCopyForState({ bench: "magnifier", edgeRays: false }, 1).hint;
    assert.match(magHint, /Drag left/);
    assert.match(magHint, /on the glass/);
    assert.match(magHint, /focus zone/);
    assert.match(viewCopyForState({ bench: "magnifier", edgeRays: true }, 1).hint, /Exact Snell/);
    assert.match(viewCopyForState({ bench: "spectacles", worn: false }, 1).mainTitle, /bare eye/);
    assert.match(viewCopyForState({ bench: "spectacles", worn: true }, 1).mainTitle, /prescribed glasses/);
    assert.match(viewCopyForState({ bench: "raindrop", raindropReflections: 1 }, 1).hint, /42\.4°/);
    assert.match(viewCopyForState({ bench: "raindrop", raindropReflections: 2 }, 1).hint, /reversed/);
  });
});

describe("writeReadouts", () => {
  // Writes each readout string into its matching r-key DOM element.
  it("writes readout values to matching r-prefixed elements", () => {
    const els = { "r-equation": {}, "r-power": {} };
    writeReadouts(
      { getElementById: (id) => els[id] ?? null },
      { equation: "1/u + 1/v = 1/f", power: "+3.0 D", missing: "ignored" },
    );
    assert.equal(els["r-equation"].textContent, "1/u + 1/v = 1/f");
    assert.equal(els["r-power"].textContent, "+3.0 D");
  });
});
