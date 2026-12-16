import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawProfileChart } from "./profile-chart.js";

function makeFakeCanvas() {
  const ops = [];
  const ctx = {
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    closePath: () => ops.push(["closePath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    stroke: () => ops.push(["stroke"]),
    fill: () => ops.push(["fill"]),
    fillText: (text) => ops.push(["fillText", text]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
  };
  return {
    ops,
    canvas: {
      width: 300,
      height: 195,
      getContext: (kind) => (kind === "2d" ? ctx : null),
    },
  };
}

describe("drawProfileChart", () => {
  // Returns cleanly when canvas, 2D context, or altitude profile array is absent or too short.
  it("handles missing canvas context or short profile without throwing", () => {
    assert.doesNotThrow(() => drawProfileChart(null, null));
    assert.doesNotThrow(() => drawProfileChart({ getContext: () => null }, { profile: [[100, 1, 0, 0], [200, 0, 1, 0]] }));
    const { canvas, ops } = makeFakeCanvas();
    drawProfileChart(canvas, { profile: [[100, 1, 0, 0]] });
    assert.equal(ops.length, 0);
  });

  // Renders altitude grid, 180 km O(1D) quenching reference line, three spectral curves, and legend.
  it("renders altitude grid quenching boundary spectral curves and legend", () => {
    const { canvas, ops } = makeFakeCanvas();
    drawProfileChart(canvas, {
      profile: [
        [95, 0.4, 0.01, 0.8],
        [120, 2.6, 0.04, 0.5],
        [180, 0.5, 0.45, 0.05],
        [260, 0.05, 1.9, 0.01],
        [340, 0.01, 0.5, 0.0],
      ],
    });

    const texts = ops.filter(([op]) => op === "fillText").map(([, t]) => t);
    assert.ok(texts.includes("100"));
    assert.ok(texts.includes("350"));
    assert.ok(texts.includes("O(¹D) quenched ↓"));
    assert.ok(texts.includes("557.7 O"));
    assert.ok(texts.includes("630.0 O"));
    assert.ok(texts.includes("427.8 N₂⁺"));
    assert.ok(ops.some(([op]) => op === "setLineDash"));
    assert.equal(ops.filter(([op]) => op === "fill").length, 3);
  });
});
