import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  classifyAxis,
  einthovenBanner,
  formatHeadStats,
  formatHeartStats,
  formatSilentStats,
  headInsightText,
} from "./readouts.js";

describe("classifyAxis", () => {
  // Classifies left, normal, and right axis ranges cleanly at clinical boundaries.
  it("classifies left normal and right electrical axis ranges", () => {
    assert.equal(classifyAxis(-45), "Left axis deviation");
    assert.equal(classifyAxis(-30), "Normal axis");
    assert.equal(classifyAxis(60), "Normal axis");
    assert.equal(classifyAxis(90), "Normal axis");
    assert.equal(classifyAxis(135), "Right axis deviation");
  });
});

describe("headInsightText", () => {
  // Explains center blindness, radial blindness, 4-shell skull smearing, sphere, and infinite models.
  it("returns targeted explanation for each conductor and orientation regime", () => {
    assert.match(headInsightText({ depth: 0, model: "shells" }, true), /centre/);
    assert.match(headInsightText({ depth: 62, model: "shells" }, true), /Sarvas/);
    assert.match(headInsightText({ depth: 62, model: "shells" }, false), /skull/);
    assert.match(headInsightText({ depth: 62, model: "sphere" }, false), /3×/);
    assert.match(headInsightText({ depth: 62, model: "infinite" }, false), /Infinite/);
  });
});

describe("einthovenBanner", () => {
  // Reports error on nonzero residual, warning on limb swaps, and ok when normal.
  it("selects error warning or ok banner class for residual and swap modes", () => {
    const err = einthovenBanner(
      { axis: 60, swap: "none" },
      { leadI: 0.5, einthovenResidual: 0.25, estimatedAxisDeg: 60 },
    );
    assert.equal(err.className, "banner banner-error");
    assert.match(err.text, /Mislabelled/);

    const warnArm = einthovenBanner(
      { axis: 60, swap: "ra-la" },
      { leadI: -0.5, einthovenResidual: 0, estimatedAxisDeg: 120 },
    );
    assert.equal(warnArm.className, "banner banner-warn");
    assert.match(warnArm.text, /inverted/);

    const warnOther = einthovenBanner(
      { axis: 60, swap: "ra-ll" },
      { leadI: -0.3, einthovenResidual: 0, estimatedAxisDeg: -120 },
    );
    assert.equal(warnOther.className, "banner banner-warn");
    assert.match(warnOther.text, /RA-LL/);

    const ok = einthovenBanner(
      { axis: 60, swap: "none" },
      { leadI: 0.5, einthovenResidual: 0, estimatedAxisDeg: 60 },
    );
    assert.equal(ok.className, "banner banner-ok");
    assert.match(ok.text, /holds/);
  });
});

describe("formatHeadStats", () => {
  // Formats EEG range, MEG silent vs active peak, radial percent, and radius.
  it("formats head summary metrics for active and MEG-silent cases", () => {
    const active = formatHeadStats(
      { eegMinUv: -1.234, eegMaxUv: 1.567, megMaxAbsFt: 42.34, radialFraction: 0.12, dipoleRadiusMm: 62.4 },
      false,
    );
    assert.equal(active.eegRange, "-1.23 to +1.57 µV");
    assert.equal(active.megPeak, "±42.3 fT");
    assert.equal(active.radialPct, "12% radial");
    assert.equal(active.dipoleDepth, "62 mm from centre");

    const silent = formatHeadStats(
      { eegMinUv: -0.5, eegMaxUv: 2.0, megMaxAbsFt: 0, radialFraction: 1, dipoleRadiusMm: 62 },
      true,
    );
    assert.equal(silent.megPeak, "0.00 fT (silent)");
    assert.equal(silent.radialPct, "100% radial");
  });
});

describe("formatHeartStats", () => {
  // Formats limb leads to three decimals and appends clinical axis classification.
  it("formats limb leads and clinical axis label", () => {
    const s = formatHeartStats({ leadI: 0.58, leadII: 1.16, leadIII: 0.58, estimatedAxisDeg: 60 });
    assert.equal(s.leadI, "0.580 mV");
    assert.equal(s.leadII, "1.160 mV");
    assert.equal(s.leadIII, "0.580 mV");
    assert.equal(s.apparentAxis, "60° (Normal axis)");
  });
});

describe("formatSilentStats", () => {
  // Formats sensor difference in scientific notation, dipole norms, and MNE error.
  it("formats silent source summary readouts", () => {
    const s = formatSilentStats({
      maxSensorDiffUv: 1.2e-15,
      trueNormNam: 10,
      combinedNormNam: 15.62,
      mneLocErrorMm: 0,
    });
    assert.equal(s.maxDiff, "1.20e-15 µV");
    assert.equal(s.normA, "10.0 nA·m");
    assert.equal(s.normB, "15.6 nA·m");
    assert.equal(s.mneErr, "0.0 mm");
  });
});
