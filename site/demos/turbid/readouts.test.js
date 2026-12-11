import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  formatControlLabels,
  formatHandReadouts,
  formatHeadReadouts,
  formatSlabReadouts,
  renderReadoutsHtml,
} from "./readouts.js";
import { defaultState } from "./state.js";

describe("formatControlLabels", () => {
  // formatControlLabels formats every slider readout with units and signs
  test("formats default state slider labels with units and explicit signs", () => {
    const labels = formatControlLabels(defaultState());
    assert.equal(labels["slab-rho-val"], "25 mm");
    assert.equal(labels["slab-mua-val"], "0.010 mm⁻¹");
    assert.equal(labels["slab-musp-val"], "1.00 mm⁻¹");
    assert.equal(labels["head-hbo2-val"], "+6.0 µM");
    assert.equal(labels["head-hbr-val"], "-3.0 µM");
    assert.equal(labels["hand-oxy-val"], "96%");
    assert.equal(labels["hand-mel-val"], "3%");
  });
});

describe("formatSlabReadouts", () => {
  // formatSlabReadouts maps slab summary numbers to human-readable pairs
  test("formats attenuation, depth, DPF, path, reflectance and total reflectance", () => {
    const pairs = formatSlabReadouts({
      muEff: 0.17407,
      penetrationDepthMm: 5.745,
      dpf: 7.28,
      meanPathMm: 182.0,
      dipoleReflectanceAtRho: 1.79e-6,
      mcTotalReflectance: 0.614,
    });
    assert.equal(pairs.length, 6);
    assert.deepEqual(pairs[0], ["μ_eff", "0.1741 mm⁻¹"]);
    assert.deepEqual(pairs[1], ["Penetration depth δ", "5.75 mm"]);
    assert.deepEqual(pairs[5], ["Total reflectance", "61.4%"]);
  });
});

describe("formatHeadReadouts", () => {
  // formatHeadReadouts displays isosbestic point, short-channel scalp share and MBLL values
  test("formats fNIRS head readouts cleanly", () => {
    const pairs = formatHeadReadouts({
      isosbesticNm: 797.0,
      shortScalpSkullFraction: 0.994,
      rawDeltaHbo2Um: 8.12,
      rawDeltaHbrUm: -2.01,
      cleanDeltaHbo2Um: 6.0,
      cleanDeltaHbrUm: -3.0,
    });
    assert.equal(pairs.length, 4);
    assert.deepEqual(pairs[0], ["Isosbestic point", "797.0 nm"]);
    assert.deepEqual(pairs[1], ["Short 8 mm scalp+skull", "99.4%"]);
    assert.deepEqual(pairs[3], ["Clean MBLL ΔHbO₂ / ΔHbR", "6.00 / -3.00 µM"]);
  });
});

describe("formatHandReadouts", () => {
  // formatHandReadouts computes finite red-to-blue ratios and caps near-zero blue cleanly
  test("formats transmittance percentages, ratio and Jensen skin mean free path", () => {
    const pairs = formatHandReadouts({
      summary: { transmittanceRgb: [0.0415, 0.0007, 0.00001] },
      materials: [{}, {}, { meanFreePathMm: [3.67, 1.37, 0.68] }],
    });
    assert.deepEqual(pairs[0], ["Finger red transmittance", "4.15%"]);
    assert.deepEqual(pairs[3], ["Red / Blue ratio", "4,150×"]);
    assert.deepEqual(pairs[4], ["Skin red ℓ_d (Jensen)", "3.67 mm"]);

    const zeroBlue = formatHandReadouts({
      summary: { transmittanceRgb: [0.02, 0.0, 0.0] },
      materials: [{}, {}, { meanFreePathMm: [3.67, 1.37, 0.68] }],
    });
    assert.deepEqual(zeroBlue[3], ["Red / Blue ratio", "> 10,000×"]);
  });
});

describe("renderReadoutsHtml", () => {
  // renderReadoutsHtml builds span/strong readout markup from key-value pairs
  test("serializes label-value pairs into span markup", () => {
    assert.equal(
      renderReadoutsHtml([["A", "1"], ["B", "2"]]),
      "<span>A:<strong>1</strong></span><span>B:<strong>2</strong></span>",
    );
    assert.equal(renderReadoutsHtml([]), "");
  });
});
