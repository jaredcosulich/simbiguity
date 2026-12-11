import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawAxonSpacetime,
  drawAxonTraces,
  drawFiCurveChart,
  drawGatesChart,
  drawMembraneChart,
  drawNetworkConductances,
  drawNetworkVoltages,
  scaleLinear,
  voltageToRgb,
} from "./charts.js";

function makeFakeCanvas(width = 520, height = 220) {
  const ops = [];
  const ctx = {
    strokeStyle: "",
    fillStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    textBaseline: "",
    save: () => ops.push("save"),
    restore: () => ops.push("restore"),
    setTransform: () => ops.push("setTransform"),
    clearRect: () => ops.push("clearRect"),
    beginPath: () => ops.push("beginPath"),
    moveTo: () => ops.push("moveTo"),
    lineTo: () => ops.push("lineTo"),
    stroke: () => ops.push("stroke"),
    fill: () => ops.push("fill"),
    fillRect: () => ops.push("fillRect"),
    strokeRect: () => ops.push("strokeRect"),
    fillText: (text) => ops.push(["fillText", text]),
    translate: () => ops.push("translate"),
    rotate: () => ops.push("rotate"),
    setLineDash: () => ops.push("setLineDash"),
    arc: () => ops.push("arc"),
    measureText: (text) => ({ width: text.length * 6 }),
  };
  return {
    ops,
    canvas: {
      width: 0,
      height: 0,
      getBoundingClientRect: () => ({ width, height }),
      getContext: () => ctx,
    },
  };
}

describe("neurons chart helpers", () => {
  // Maps voltages from rest (-80 mV) to spike peak (+45 mV) into valid RGB triples.
  it("maps membrane voltages to distinct clamped RGB colours", () => {
    const rest = voltageToRgb(-80);
    const mid = voltageToRgb(-10);
    const peak = voltageToRgb(45);
    for (const rgb of [rest, mid, peak, voltageToRgb(-200), voltageToRgb(200)]) {
      assert.equal(rgb.length, 3);
      for (const c of rgb) {
        assert.ok(c >= 0 && c <= 255 && Number.isInteger(c));
      }
    }
    assert.ok(peak[0] > rest[0], "spike peak should be much warmer/brighter in red than rest");
  });

  // Linearly scales domain coordinates to pixel positions cleanly.
  it("scales domain coordinates linearly and handles degenerate range", () => {
    assert.equal(scaleLinear(5, 0, 10, 100, 200), 150);
    assert.equal(scaleLinear(0, 0, 0, 42, 84), 42);
  });

  // Renders all seven membrane, axon, and network charts onto a 2D canvas context.
  it("renders membrane axon and network charts cleanly", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const hh = {
        tMs: [0, 2, 3, 5],
        vMv: [-65, -60, 38, -72],
        m: [0.05, 0.2, 0.95, 0.1],
        h: [0.6, 0.55, 0.3, 0.2],
        n: [0.32, 0.35, 0.55, 0.7],
        iExt: [0, 15, 15, 0],
        metrics: { peakMv: 38 },
      };
      const c1 = makeFakeCanvas();
      drawMembraneChart(c1.canvas, hh);
      assert.ok(c1.ops.includes("stroke"));

      const c2 = makeFakeCanvas();
      drawGatesChart(c2.canvas, hh);
      assert.ok(c2.ops.includes("stroke"));

      const fi = {
        currentsNa: [0, 1.5, 2.0, 4.0],
        simulatedHz: [0, 0, 72.1, 145],
        analyticHz: [0, 0, 72.13, 145],
        metrics: { rheobaseNa: 1.5, rateAt2NaHz: 72.13, maxRateHz: 145 },
      };
      const c3 = makeFakeCanvas();
      drawFiCurveChart(c3.canvas, fi);
      assert.ok(c3.ops.includes("fill"));

      const prop = {
        positionsMm: [0.5, 1.5, 2.5],
        isActive: [true, false, true],
        frameTimesMs: [0, 1],
        voltageMatrix: [
          [-65, -65, -65],
          [35, -30, -65],
        ],
        metrics: { nComp: 3, nFrames: 2, elecAPosMm: 0.5, elecBPosMm: 2.5, totalLengthMm: 3.0 },
      };
      const c4 = makeFakeCanvas();
      drawAxonSpacetime(c4.canvas, prop);
      assert.ok(c4.ops.includes("fillRect"));

      const c5 = makeFakeCanvas();
      drawAxonTraces(c5.canvas, {
        times: [0, 1, 2],
        traceA: [-65, 30, -70],
        traceB: [-65, -60, 30],
        labelA: "Near",
        labelB: "Far",
        tA: 1.0,
        tB: 2.0,
      });
      assert.ok(c5.ops.includes("stroke"));

      const osc = {
        tMs: [0, 10, 20],
        vAMv: [-65, 35, -75],
        vBMv: [-65, -75, 35],
        gAB: [0, 1.2, 0.1],
        gBA: [0, 0.1, 1.2],
      };
      const c6 = makeFakeCanvas();
      drawNetworkVoltages(c6.canvas, osc);
      assert.ok(c6.ops.includes("stroke"));

      const c7 = makeFakeCanvas();
      drawNetworkConductances(c7.canvas, osc);
      assert.ok(c7.ops.includes("stroke"));
    } finally {
      globalThis.window = prevWindow;
    }
  });
});
