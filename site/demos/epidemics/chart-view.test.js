import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawCurveChart, extractHistorySeries } from "./chart-view.js";

function makeFakeCanvas() {
  const ops = [];
  const ctx = {
    save: () => ops.push("save"),
    restore: () => ops.push("restore"),
    scale: () => {},
    fillRect: () => ops.push("fillRect"),
    beginPath: () => {},
    moveTo: () => {},
    lineTo: () => {},
    stroke: () => ops.push("stroke"),
    setLineDash: () => {},
    fillText: (txt) => ops.push(["text", txt]),
    measureText: (txt) => ({ width: txt.length * 6 }),
  };
  return {
    ops,
    clientWidth: 460,
    clientHeight: 288,
    width: 0,
    height: 0,
    getContext: () => ctx,
  };
}

function sampleSnap() {
  return {
    historyLen: 3,
    historyStride: 8,
    history: new Float32Array([
      0, 0.95, 0.05, 0.0, 0.95, 0.05, 0.0, 0.05,
      10, 0.6, 0.25, 0.15, 0.58, 0.27, 0.15, 0.12,
      20, 0.3, 0.1, 0.6, 0.28, 0.11, 0.61, 0.04,
    ]),
    ensembleRuns: 2,
    ensembleStride: 3,
    ensemble: new Float32Array([0.01, 0.02, 0.0, 0.01, 0.08, 0.14]),
    readouts: { r0: 2.5 },
  };
}

describe("extractHistorySeries", () => {
  // Unpacks interleaved 8-column history floats into named time-series arrays.
  it("unpacks interleaved history buffer into named series", () => {
    const s = extractHistorySeries(sampleSnap());
    assert.equal(s.netS.length, 3);
    assert.equal(s.netI[1][0], 10);
    assert.ok(Math.abs(s.netI[1][1] - 0.25) < 1e-6);
    assert.ok(Math.abs(s.cmpI[2][1] - 0.04) < 1e-6);
  });
});

describe("drawCurveChart", () => {
  // Renders all four scene chart modes cleanly without throwing and draws expected legends.
  it("draws curves and legends across all four scene modes", () => {
    for (const scene of ["well-mixed", "fizzle", "vaccination", "distancing"]) {
      const canvas = makeFakeCanvas();
      drawCurveChart(canvas, sampleSnap(), { scene, strategy: "targeted" });
      assert.equal(canvas.width, 460);
      assert.equal(canvas.height, 288);
      assert.ok(canvas.ops.includes("stroke"));
      assert.ok(canvas.ops.some((op) => Array.isArray(op) && op[0] === "text"));
    }
  });
});
