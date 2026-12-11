import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  defaultPresetForPanel,
  formatMaskedReadouts,
  formatOverfitReadouts,
  formatProbeReadouts,
  formatScalingReadouts,
} from "./readouts.js";

describe("learn readouts", () => {
  // Maps each demo panel identifier to its curated default preset key.
  it("maps every panel to its default preset", () => {
    assert.equal(defaultPresetForPanel("probes"), "clean-probes");
    assert.equal(defaultPresetForPanel("overfit"), "overfitting");
    assert.equal(defaultPresetForPanel("masked"), "masked-restore");
    assert.equal(defaultPresetForPanel("scaling"), "scaling-law");
  });

  // Formats probe accuracies and peak attention token into human-readable labels.
  it("formats probe panel readouts cleanly", () => {
    const out = formatProbeReadouts({
      linearTestAcc: 0.425,
      attentiveTestAcc: 0.979,
      shuffledAcc: 0.25,
      peakAttentionToken: 5,
      peakAttentionWeight: 0.912,
    });
    assert.equal(out["ro-lin-acc"], "42.5%");
    assert.equal(out["ro-att-acc"], "97.9%");
    assert.equal(out["ro-shuf-acc"], "25.0%");
    assert.equal(out["ro-peak-attn"], "t5 (91%)");
  });

  // Formats overfitting percentages and generalisation gap in percentage points.
  it("formats overfitting panel readouts and generalisation gap", () => {
    const out = formatOverfitReadouts({
      selectedTrainAcc: 1.0,
      selectedTestAcc: 0.525,
      shuffledTestAcc: 0.5,
    });
    assert.equal(out["ro-of-train"], "100.0%");
    assert.equal(out["ro-of-test"], "52.5%");
    assert.equal(out["ro-of-gap"], "47.5 pp");
    assert.equal(out["ro-of-shuf"], "50.0%");
  });

  // Formats masked reconstruction metrics and RVQ MSE drop.
  it("formats masked restoration and scaling law readouts", () => {
    const masked = formatMaskedReadouts({
      maskedR2: 0.9234,
      maskedMse: 0.0412,
      hiddenCount: 72,
      totalCells: 96,
      rvqMseLevel1: 0.412,
      rvqMseLast: 0.058,
    });
    assert.equal(masked["ro-mask-r2"], "0.923");
    assert.equal(masked["ro-mask-mse"], "0.041");
    assert.equal(masked["ro-mask-hidden"], "72 / 96");
    assert.equal(masked["ro-rvq-drop"], "0.412 → 0.058");

    const scaling = formatScalingReadouts({
      exponent: -0.2754,
      rSquared: 0.9812,
      maxLoss: 1.04,
      minLoss: 0.42,
      bestAcc: 0.875,
    });
    assert.equal(scaling["ro-scale-exp"], "-0.275");
    assert.equal(scaling["ro-scale-r2"], "0.981");
    assert.equal(scaling["ro-scale-loss"], "1.04 → 0.42");
    assert.equal(scaling["ro-scale-best"], "87.5%");
  });
});
