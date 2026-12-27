import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  fmtDioptres,
  fmtLen,
  formatThinLensEquation,
  readoutText,
  writeReadouts,
} from "./readouts.js";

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

  // Formats anamorphic cylinder reflection readouts.
  it("formats anamorphic cylinder bench readouts", () => {
    const anam = readoutText({
      bench: "anamorphic",
      focalLengthM: 0.04,
      eyePointM: 0.44,
      objectDistanceM: 0.14,
      magnification: 1.6,
    });
    assert.equal(anam.equation, "r = d − 2(d·n)n → table y = 0");
    assert.equal(anam.blur, "Exact specular reflection");
    assert.match(anam.magnification, /1\.60×/);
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
