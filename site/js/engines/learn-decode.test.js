import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  decodeMaskedRestore,
  decodeOverfitSweep,
  decodeProbeCompare,
  decodeScalingLaw,
} from "./learn-decode.js";

describe("learn-decode", () => {
  // Unpacks probe training curves, attention weights, recording rows, and metrics cleanly.
  it("decodes probe comparison buffers and summary metrics", () => {
    const out = [
      1, 1.2, 1.1,
      2, 0.8, 0.4,
      0.1, 0.9,
      1, 2, 3, 4, 5, 6, 7, 8,
      9, 10, 11, 12, 13, 14, 15, 16,
    ];
    const metrics = [0.95, 0.52, 0.99, 0.98, 0.25, 2, 2, 1, 1, 0.9];
    const res = decodeProbeCompare(out, metrics);

    assert.deepEqual(res.stepIdx, [1, 2]);
    assert.deepEqual(res.linearLoss, [1.2, 0.8]);
    assert.deepEqual(res.attentiveLoss, [1.1, 0.4]);
    assert.deepEqual(res.attentionWeights, [0.1, 0.9]);
    assert.equal(res.sampleRecording.length, 2);
    assert.deepEqual(res.sampleRecording[1], [9, 10, 11, 12, 13, 14, 15, 16]);
    assert.equal(res.metrics.attentiveTestAcc, 0.98);
    assert.equal(res.metrics.trueEventToken, 1);
    assert.equal(res.metrics.peakAttentionToken, 1);
  });

  // Unpacks overfitting sweep points and feature weights into structured arrays.
  it("decodes overfitting sweep curves and learned feature weights", () => {
    const out = [2, 0.8, 0.75, 50, 1.0, 0.52, 0.9, -0.4, 0.1];
    const metrics = [3, 20, 1.0, 0.52, 0.48, 0.0, 2, 0, 0, 0];
    const res = decodeOverfitSweep(out, metrics);

    assert.deepEqual(res.featureCounts, [2, 50]);
    assert.deepEqual(res.trainAcc, [0.8, 1.0]);
    assert.deepEqual(res.testAcc, [0.75, 0.52]);
    assert.deepEqual(res.weights, [0.9, -0.4, 0.1]);
    assert.equal(res.metrics.selectedFeatures, 3);
    assert.equal(res.metrics.nTrain, 20);
  });

  // Unpacks original, boolean mask, masked, restored buffers and RVQ per-level MSEs.
  it("decodes masked restoration matrices and rvq error progression", () => {
    const out = [
      1, 2, 3, 4,
      0, 1, 1, 0,
      1, 0, 0, 4,
      1, 1.9, 3.1, 4,
      0.5, 0.2, 0.08,
    ];
    const metrics = [0.5, 0.94, 0.01, 2, 4, 3, 0.5, 0.08, 2, 2];
    const res = decodeMaskedRestore(out, metrics);

    assert.deepEqual(res.original, [1, 2, 3, 4]);
    assert.deepEqual(res.mask, [false, true, true, false]);
    assert.deepEqual(res.masked, [1, 0, 0, 4]);
    assert.deepEqual(res.restored, [1, 1.9, 3.1, 4]);
    assert.deepEqual(res.rvqMses, [0.5, 0.2, 0.08]);
    assert.equal(res.channels, 2);
    assert.equal(res.timeSteps, 2);
    assert.equal(res.metrics.hiddenCount, 2);
  });

  // Unpacks scaling law quadruples and power-law fit parameters.
  it("decodes scaling law quadruples and exponent metrics", () => {
    const out = [
      28, 0.9, 0.65, 0.88,
      200, 0.5, 0.85, 0.52,
    ];
    const metrics = [1.8, -0.25, 0.99, 0.5, 0.9, 0.85, 2, 0, 0, 0];
    const res = decodeScalingLaw(out, metrics);

    assert.deepEqual(res.paramCounts, [28, 200]);
    assert.deepEqual(res.testLosses, [0.9, 0.5]);
    assert.deepEqual(res.testAccs, [0.65, 0.85]);
    assert.deepEqual(res.fittedLosses, [0.88, 0.52]);
    assert.equal(res.metrics.exponent, -0.25);
    assert.equal(res.metrics.rSquared, 0.99);
  });
});
