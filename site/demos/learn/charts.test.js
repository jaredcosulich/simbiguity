import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawAttentionChart,
  drawMaskedHeatmaps,
  drawOverfitCurveChart,
  drawOverfitWeightsChart,
  drawProbeLossChart,
  drawRvqErrorChart,
  drawScalingAccuracyChart,
  drawScalingLawChart,
} from "./charts.js";

function makeMockCanvas() {
  const ops = [];
  const ctx = {
    save() {},
    restore() {},
    setTransform() {},
    clearRect() {},
    fillRect(x, y, w, h) { ops.push(["fillRect", x, y, w, h]); },
    strokeRect(x, y, w, h) { ops.push(["strokeRect", x, y, w, h]); },
    beginPath() {},
    moveTo() {},
    lineTo() {},
    arc() {},
    fill() { ops.push(["fill"]); },
    stroke() { ops.push(["stroke"]); },
    setLineDash() {},
    translate() {},
    rotate() {},
    fillText(t) { ops.push(["text", t]); },
  };
  return {
    ops,
    canvas: {
      width: 0,
      height: 0,
      clientWidth: 520,
      clientHeight: 220,
      getBoundingClientRect() { return { width: 520, height: 220 }; },
      getContext() { return ctx; },
    },
  };
}

describe("learn charts", () => {
  // Renders probe training loss curves and attention bar charts on a mock 2D canvas.
  it("draws probe loss and attention charts", () => {
    globalThis.window = { devicePixelRatio: 1 };
    const res = {
      stepIdx: [1, 2, 3],
      linearLoss: [1.3, 1.1, 0.9],
      attentiveLoss: [1.3, 0.6, 0.2],
      attentionWeights: [0.02, 0.94, 0.02, 0.02],
      metrics: { trueEventToken: 1 },
    };
    const m1 = makeMockCanvas();
    drawProbeLossChart(m1.canvas, res);
    assert.ok(m1.ops.some((o) => o[0] === "stroke"));

    const m2 = makeMockCanvas();
    drawAttentionChart(m2.canvas, res, 1);
    assert.ok(m2.ops.some((o) => o[0] === "text" && String(o[1]).includes("True event token")));
  });

  // Renders overfitting accuracy curves and learned feature weight bars.
  it("draws overfitting curve and weights charts", () => {
    globalThis.window = { devicePixelRatio: 1 };
    const res = {
      featureCounts: [2, 10, 20, 50],
      trainAcc: [0.75, 0.9, 1.0, 1.0],
      testAcc: [0.65, 0.58, 0.52, 0.5],
      weights: [0.8, -0.7, 0.3, -0.4, 0.2],
      metrics: {
        selectedFeatures: 50,
        nTrain: 20,
        selectedTrainAcc: 1.0,
        selectedTestAcc: 0.5,
      },
    };
    const m1 = makeMockCanvas();
    drawOverfitCurveChart(m1.canvas, res);
    assert.ok(m1.ops.some((o) => o[0] === "fill"));

    const m2 = makeMockCanvas();
    drawOverfitWeightsChart(m2.canvas, res);
    assert.ok(m2.ops.filter((o) => o[0] === "fillRect").length >= 5);
  });

  // Renders masked recording heatmaps, RVQ error bars, log-log scaling law, and scaling accuracy bars.
  it("draws masked heatmaps rvq error scaling law and scaling accuracy charts", () => {
    globalThis.window = { devicePixelRatio: 1 };
    const maskedRes = {
      channels: 2,
      timeSteps: 2,
      original: [1.0, -0.5, 0.8, -0.9],
      mask: [false, true, true, false],
      restored: [1.0, -0.4, 0.7, -0.9],
      rvqMses: [0.4, 0.2, 0.08],
      metrics: { maskRatio: 0.5, maskedR2: 0.94 },
    };
    const m1 = makeMockCanvas();
    drawMaskedHeatmaps(m1.canvas, maskedRes);
    assert.ok(m1.ops.some((o) => o[0] === "strokeRect"));

    const m2 = makeMockCanvas();
    drawRvqErrorChart(m2.canvas, maskedRes);
    assert.ok(m2.ops.some((o) => o[0] === "text" && o[1] === "0.400"));

    const scalingRes = {
      paramCounts: [30, 60, 120, 240, 420],
      testLosses: [1.0, 0.8, 0.65, 0.52, 0.42],
      fittedLosses: [0.98, 0.81, 0.66, 0.53, 0.43],
      testAccs: [0.6, 0.7, 0.78, 0.85, 0.9],
      metrics: { coeff: 3.1, exponent: -0.32, rSquared: 0.98 },
    };
    const m3 = makeMockCanvas();
    drawScalingLawChart(m3.canvas, scalingRes);
    assert.ok(m3.ops.some((o) => o[0] === "fill"));

    const m4 = makeMockCanvas();
    drawScalingAccuracyChart(m4.canvas, scalingRes);
    assert.ok(m4.ops.some((o) => o[0] === "text" && o[1] === "90%"));
  });
});
