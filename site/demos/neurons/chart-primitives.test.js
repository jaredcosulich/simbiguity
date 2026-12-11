import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawGridAndAxes,
  scaleLinear,
  setupCanvas,
  strokeSeries,
  voltageToRgb,
} from "./chart-primitives.js";

function makeFakeCanvas(width = 480, height = 220) {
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
    setTransform: (...args) => ops.push(["setTransform", ...args]),
    clearRect: (...args) => ops.push(["clearRect", ...args]),
    beginPath: () => ops.push("beginPath"),
    moveTo: (x, y) => ops.push(["moveTo", x, y]),
    lineTo: (x, y) => ops.push(["lineTo", x, y]),
    stroke: () => ops.push("stroke"),
    fill: () => ops.push("fill"),
    fillRect: (...args) => ops.push(["fillRect", ...args]),
    strokeRect: (...args) => ops.push(["strokeRect", ...args]),
    fillText: (text) => ops.push(["fillText", text]),
    translate: () => ops.push("translate"),
    rotate: () => ops.push("rotate"),
    setLineDash: () => ops.push("setLineDash"),
    arc: () => ops.push("arc"),
    measureText: (text) => ({ width: text.length * 6 }),
  };
  const canvas = {
    width: 0,
    height: 0,
    getBoundingClientRect: () => ({ width, height }),
    getContext: () => ctx,
  };
  return { canvas, ctx, ops };
}

describe("voltageToRgb", () => {
  // Maps voltages across rest, threshold, and spike peak into valid integer RGB channels.
  it("maps low mid and peak voltages into clamped RGB channels", () => {
    for (const v of [-200, -80, -50, -10, 0, 45, 200]) {
      const rgb = voltageToRgb(v);
      assert.equal(rgb.length, 3);
      for (const c of rgb) {
        assert.ok(c >= 0 && c <= 255 && Number.isInteger(c));
      }
    }
    assert.ok(voltageToRgb(45)[0] > voltageToRgb(-80)[0]);
  });

  // Clamps out-of-range voltages identically to the boundary endpoints.
  it("clamps voltages outside the nominal range to boundary colors", () => {
    assert.deepEqual(voltageToRgb(-150), voltageToRgb(-80));
    assert.deepEqual(voltageToRgb(120), voltageToRgb(45));
  });
});

describe("scaleLinear", () => {
  // Maps domain endpoints and midpoints linearly to target pixel bounds.
  it("interpolates linearly across positive and inverted pixel ranges", () => {
    assert.equal(scaleLinear(0, 0, 10, 100, 200), 100);
    assert.equal(scaleLinear(5, 0, 10, 100, 200), 150);
    assert.equal(scaleLinear(10, 0, 10, 200, 100), 100);
  });

  // Returns the lower pixel bound when the domain span is degenerate.
  it("returns pMin when dMin equals dMax", () => {
    assert.equal(scaleLinear(7, 3, 3, 42, 99), 42);
  });
});

describe("canvas primitives", () => {
  // Configures high-DPI canvas dimensions, draws grid/axes labels, and strokes a series polyline.
  it("sets up canvas draws grid axes and strokes series", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 2 };
    try {
      const { canvas, ctx, ops } = makeFakeCanvas(400, 200);
      const res = setupCanvas(canvas);
      assert.equal(res.w, 400);
      assert.equal(res.h, 200);
      assert.equal(canvas.width, 800);
      assert.equal(canvas.height, 400);

      const pad = { l: 48, r: 16, t: 14, b: 34 };
      drawGridAndAxes(
        ctx,
        pad,
        336,
        152,
        [
          { frac: 0, label: "0" },
          { frac: 1, label: "10" },
        ],
        [
          { frac: 0, label: "-80" },
          { frac: 1, label: "40" },
        ],
        "Time",
        "Voltage",
      );
      strokeSeries(ctx, [0, 5, 10], [-65, 30, -70], 0, 10, -80, 40, pad, 336, 152, "#b91c1c", 2);

      assert.ok(ops.some((op) => Array.isArray(op) && op[0] === "fillText" && op[1] === "Time"));
      assert.ok(ops.some((op) => Array.isArray(op) && op[0] === "lineTo"));
    } finally {
      globalThis.window = prevWindow;
    }
  });
});
