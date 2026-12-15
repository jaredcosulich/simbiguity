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
    arc: (...a) => ops.push(["arc", ...a]),
    fillText: (text) => ops.push(["fillText", text]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
  };
  return {
    ops,
    canvas: {
      width: 300,
      height: 190,
      getContext: (kind) => (kind === "2d" ? ctx : null),
    },
  };
}

describe("drawProfileChart", () => {
  // Safely returns without throwing when canvas, context, or profile payload is missing.
  it("handles missing canvas context or profile data without throwing", () => {
    assert.doesNotThrow(() => drawProfileChart(null, null));
    assert.doesNotThrow(() => drawProfileChart({ getContext: () => null }, { scene: "grow" }));
  });

  // Plots longitudinal thalweg bed, ice surface, dashed ELA line, and retreat terminus markers.
  it("renders longitudinal profile ELA line and retreat year markers", () => {
    const { canvas, ops } = makeFakeCanvas();
    drawProfileChart(canvas, {
      scene: "retreat",
      effectiveElaM: 2950,
      longitudinal: {
        bed: [3200, 2800, 2400, 2000],
        surf: [3260, 2910, 2460, 2000],
      },
      terminusHistory: [
        { year: 0, xM: 5400, bedElevM: 2300 },
        { year: 50, xM: 4200, bedElevM: 2500 },
        { year: 100, xM: 3100, bedElevM: 2700 },
      ],
    });

    const texts = ops.filter(([op]) => op === "fillText").map(([, t]) => t);
    assert.ok(texts.includes("ELA 2950 m"));
    assert.ok(texts.includes("Y0"));
    assert.ok(texts.includes("Y100"));
    assert.equal(ops.filter(([op]) => op === "arc").length, 3);
    assert.ok(ops.some(([op]) => op === "setLineDash"));
  });

  // Plots mid-valley V-vs-U cross-section with original dashed bed, carved trough, and legend.
  it("renders mid-valley V-to-U cross-section in carve mode", () => {
    const { canvas, ops } = makeFakeCanvas();
    const orig = Array.from({ length: 20 }, (_, i) => 2200 + Math.abs(i - 9.5) * 60);
    const bed = orig.map((v, i) => (Math.abs(i - 9.5) < 4 ? v - 70 : v));
    const surf = bed.map((v, i) => (Math.abs(i - 9.5) < 4 ? v + 95 : v));

    drawProfileChart(canvas, {
      scene: "carve",
      hideIce: false,
      crossSection: { xM: 4200, orig, bed, surf },
    });

    const texts = ops.filter(([op]) => op === "fillText").map(([, t]) => t);
    assert.ok(texts.includes("West ridge"));
    assert.ok(texts.includes("East ridge"));
    assert.ok(texts.includes("-- original V-valley"));
    assert.ok(texts.includes("— carved U-trough"));
    assert.ok(ops.some(([op]) => op === "setLineDash"));
  });
});
