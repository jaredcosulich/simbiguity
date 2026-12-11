import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { divergingColor, scaleLinear, strokeLine } from "./chart-primitives.js";

describe("chart-primitives", () => {
  // Maps domain endpoints and midpoints linearly and avoids division by zero on degenerate ranges.
  it("maps values linearly and guards degenerate domains", () => {
    assert.equal(scaleLinear(0, 0, 10, 100, 200), 100);
    assert.equal(scaleLinear(5, 0, 10, 100, 200), 150);
    assert.equal(scaleLinear(10, 0, 10, 100, 200), 200);
    assert.equal(scaleLinear(7, 3, 3, 10, 30), 20);
  });

  // Produces distinct RGB strings for positive, zero, and negative heatmap values with clamping.
  it("computes diverging heatmap colors for negative zero and positive values", () => {
    const zero = divergingColor(0, 2);
    const pos = divergingColor(2, 2);
    const posClamped = divergingColor(20, 2);
    const neg = divergingColor(-2, 2);
    const negClamped = divergingColor(-20, 2);

    assert.equal(zero, "rgb(248,247,242)");
    assert.equal(pos, posClamped);
    assert.equal(neg, negClamped);
    assert.notEqual(pos, zero);
    assert.notEqual(neg, zero);
    assert.notEqual(pos, neg);
  });

  // Issues moveTo and lineTo commands on a canvas context along scaled coordinates.
  it("strokes polyline paths across scaled plot coordinates", () => {
    const calls = [];
    const ctx = {
      save() {},
      restore() {},
      beginPath() {},
      moveTo(x, y) { calls.push(["M", x, y]); },
      lineTo(x, y) { calls.push(["L", x, y]); },
      stroke() { calls.push(["S"]); },
    };
    strokeLine(ctx, [0, 5, 10], [0, 0.5, 1], 0, 10, 0, 1, { l: 10, t: 20 }, 100, 50, "#0f766e");
    assert.deepEqual(calls, [
      ["M", 10, 70],
      ["L", 60, 45],
      ["L", 110, 20],
      ["S"],
    ]);
  });
});
