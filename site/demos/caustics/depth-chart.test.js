import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { computeDepthChartBounds, drawDepthProfile } from "./depth-chart.js";

function makeMockCanvas(width = 760, height = 155) {
  const ops = [];
  const texts = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    clearRect() { ops.push("clearRect"); },
    fillRect() { ops.push("fillRect"); },
    beginPath() { ops.push("beginPath"); },
    closePath() { ops.push("closePath"); },
    moveTo() {},
    lineTo() {},
    setLineDash() {},
    stroke() { ops.push("stroke"); },
    fill() { ops.push("fill"); },
    fillText(t) { texts.push(String(t)); },
  };
  return {
    width,
    height,
    getContext() { return ctx; },
    ops,
    texts,
  };
}

describe("computeDepthChartBounds", () => {
  // Verifies chart bounds pick headroom above the maximum peak ratio and map depth linearly
  test("computes y headroom and monotonic x and y coordinate transforms", () => {
    const emptyBounds = computeDepthChartBounds([], 760, 155);
    assert.equal(emptyBounds.maxPeak, 2.5);
    assert.equal(emptyBounds.xOf(0.25), emptyBounds.padL);
    assert.equal(emptyBounds.xOf(2.5), emptyBounds.padL + emptyBounds.plotW);
    assert.ok(emptyBounds.yOf(2.0) < emptyBounds.yOf(1.0));

    const peakedBounds = computeDepthChartBounds(
      [
        { depth: 0.5, peakRatio: 1.4 },
        { depth: 1.0, peakRatio: 6.2 },
      ],
      760,
      155,
    );
    assert.equal(peakedBounds.maxPeak, 7.5);
  });
});

describe("drawDepthProfile", () => {
  // Verifies depth chart draws curve, axis ticks, and focal-depth marker when lens focus is in range
  test("renders profile curve, ticks, and optional focal depth annotation", () => {
    const canvas = makeMockCanvas();
    const profile = [
      { depth: 0.25, peakRatio: 1.1 },
      { depth: 1.0, peakRatio: 5.8 },
      { depth: 2.5, peakRatio: 1.4 },
    ];
    drawDepthProfile(canvas, profile, 1.0, 1.0);
    assert.ok(canvas.ops.includes("clearRect"));
    assert.ok(canvas.ops.includes("fill"));
    assert.ok(canvas.ops.includes("stroke"));
    assert.ok(canvas.texts.some((t) => t.includes("f = 1.00 m")));
    assert.ok(canvas.texts.includes("1.0×"));
    assert.ok(canvas.texts.includes("1 m"));
  });

  // Verifies drawDepthProfile tolerates null canvas and empty profile without throwing
  test("handles missing canvas or empty profile safely", () => {
    drawDepthProfile(null, [], 1.0, 0);
    const canvas = makeMockCanvas();
    drawDepthProfile(canvas, [], 1.0, 0);
    assert.ok(canvas.ops.includes("clearRect"));
    assert.equal(canvas.texts.some((t) => t.includes("f =")), false);
  });
});
