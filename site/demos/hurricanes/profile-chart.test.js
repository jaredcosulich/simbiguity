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
      width: 310,
      height: 162,
      getContext: (kind) => (kind === "2d" ? ctx : null),
    },
  };
}

describe("drawProfileChart", () => {
  // Returns cleanly without throwing when canvas, context, or radialProfile is missing.
  it("handles missing canvas context or short profile without throwing", () => {
    assert.doesNotThrow(() => drawProfileChart(null, null));
    assert.doesNotThrow(() => drawProfileChart({ getContext: () => null }, { radialProfile: [] }));
    const { canvas, ops } = makeFakeCanvas();
    drawProfileChart(canvas, { radialProfile: [{ rKm: 0, vMs: 0, pHpa: 950 }] });
    assert.equal(ops.length, 0);
  });

  // Renders wind speed curve, pressure curve, R_max marker, and Potential Intensity reference line.
  it("plots Holland wind pressure curves Rmax and PI marker", () => {
    const { canvas, ops } = makeFakeCanvas();
    drawProfileChart(canvas, {
      rmaxKm: 42,
      vmaxMs: 63,
      potentialIntensityMs: 68,
      radialProfile: [
        { rKm: 0, vMs: 0, pHpa: 942 },
        { rKm: 42, vMs: 63, pHpa: 968 },
        { rKm: 120, vMs: 32, pHpa: 998 },
        { rKm: 240, vMs: 15, pHpa: 1007 },
      ],
    });

    const texts = ops.filter(([op]) => op === "fillText").map(([, t]) => t);
    assert.ok(texts.includes("V(r) m/s"));
    assert.ok(texts.includes("p(r) hPa"));
    assert.ok(texts.includes("PI 68 m/s"));
    assert.ok(texts.includes("R_m 42 km"));
    assert.ok(texts.includes("240 km"));
    assert.ok(ops.some(([op]) => op === "setLineDash"));
    assert.ok(ops.filter(([op]) => op === "stroke").length >= 4);
  });
});
