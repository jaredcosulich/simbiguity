import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawBasalAreaPlot, drawYodaPlot } from "./plots.js";

function makeCanvasMock() {
  const calls = [];
  const ctx = {
    save: () => calls.push("save"),
    restore: () => calls.push("restore"),
    scale: () => {},
    clearRect: () => {},
    fillRect: () => calls.push("fillRect"),
    strokeRect: () => {},
    beginPath: () => {},
    moveTo: () => {},
    lineTo: () => {},
    closePath: () => {},
    fill: () => calls.push("fill"),
    stroke: () => calls.push("stroke"),
    arc: () => calls.push("arc"),
    setLineDash: () => {},
    fillText: (t) => calls.push(`text:${t}`),
    globalAlpha: 1,
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    textBaseline: "",
  };
  const canvas = {
    width: 0,
    height: 0,
    clientWidth: 320,
    clientHeight: 160,
    getContext: () => ctx,
  };
  return { canvas, calls };
}

describe("drawBasalAreaPlot", () => {
  // Safely returns without throwing when canvas or history is null or empty.
  it("handles null canvas and empty history safely", () => {
    drawBasalAreaPlot(null, new Float32Array(0), 0, 500);
    const { canvas } = makeCanvasMock();
    const origWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      drawBasalAreaPlot(canvas, new Float32Array(0), 0, 500);
      assert.equal(canvas.width, 320);
    } finally {
      globalThis.window = origWindow;
    }
  });

  // Renders stacked species basal-area ribbons and current year cursor for multi-year history.
  it("renders stacked ribbons for multi year history", () => {
    const { canvas, calls } = makeCanvasMock();
    const history = new Float32Array([
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0,
      10, 4, 2, 0.5, 0.2, 0.1, 6.8, 120, 333, 5, 0.4, 2.1,
      300, 1, 2, 5, 8, 28, 44.0, 90, 250, 450, 0.08, 5.2,
    ]);
    const origWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      drawBasalAreaPlot(canvas, history, 300, 500);
      assert.ok(calls.filter((c) => c === "fill").length >= 5);
    } finally {
      globalThis.window = origWindow;
    }
  });
});

describe("drawYodaPlot", () => {
  // Renders log-log self-thinning trajectory and slope label when thinning points are present.
  it("renders yoda trajectory and slope annotation", () => {
    const { canvas, calls } = makeCanvasMock();
    const history = new Float32Array([
      10, 0, 10, 0, 0, 0, 10, 800, 5000, 2.0, 0.3, 2.2,
      40, 0, 35, 0, 0, 0, 35, 400, 2500, 15.0, 0.1, 4.1,
      90, 0, 48, 0, 0, 0, 48, 120, 750, 110.0, 0.08, 4.8,
    ]);
    const origWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      drawYodaPlot(canvas, history, -1.42);
      assert.ok(calls.some((c) => c.includes("-1.42")));
      assert.ok(calls.includes("arc"));
    } finally {
      globalThis.window = origWindow;
    }
  });
});
