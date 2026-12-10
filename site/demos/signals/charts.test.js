import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { computeSymmetricRange, drawAxes, linearTicks } from "./charts.js";

function mockCtx() {
  const calls = { fillText: [], stroke: 0 };
  return {
    calls,
    strokeStyle: "",
    fillStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    textBaseline: "",
    beginPath() {},
    moveTo() {},
    lineTo() {},
    stroke() {
      calls.stroke += 1;
    },
    fillText(text) {
      calls.fillText.push(text);
    },
    save() {},
    restore() {},
    translate() {},
    rotate() {},
  };
}

describe("computeSymmetricRange", () => {
  // Computes a symmetric half-integer ceiling respecting minimum floor and margin.
  it("respects minAbs floor and rounds up to half-unit steps", () => {
    assert.equal(computeSymmetricRange([[0.2, -0.3]], 1.4, 1.15), 2.0);
    assert.equal(computeSymmetricRange([[0, 3.0], [-4.0, 1.0]], 1.4, 1.15), 5.0);
  });

  // Ignores non-finite entries when computing the display range.
  it("ignores non-finite values without producing NaN", () => {
    assert.equal(computeSymmetricRange([[NaN, Infinity, -2.0]], 1.0, 1.0), 2.0);
  });
});

describe("linearTicks", () => {
  // Produces evenly spaced fractional ticks from min to max with custom formatting.
  it("generates evenly spaced ticks from zero to one", () => {
    const ticks = linearTicks(-2, 2, 5, (v) => v.toFixed(1));
    assert.equal(ticks.length, 5);
    assert.deepEqual(ticks[0], { frac: 0, label: "-2.0" });
    assert.deepEqual(ticks[2], { frac: 0.5, label: "0.0" });
    assert.deepEqual(ticks[4], { frac: 1, label: "2.0" });
  });

  // Enforces at least two ticks even when count is smaller than two.
  it("clamps tick count to at least two endpoints", () => {
    const ticks = linearTicks(0, 10, 1);
    assert.equal(ticks.length, 2);
    assert.equal(ticks[0].frac, 0);
    assert.equal(ticks[1].frac, 1);
  });
});

describe("drawAxes", () => {
  // Draws gridlines, axes, tick labels, and axis titles on a 2D canvas context.
  it("draws gridlines ticks and axis labels onto canvas context", () => {
    const ctx = mockCtx();
    drawAxes(
      ctx,
      { left: 50, right: 20, top: 10, bottom: 30 },
      400,
      200,
      "Time",
      "Amplitude",
      linearTicks(0, 1, 3),
      linearTicks(-1, 1, 3),
    );
    assert.ok(ctx.calls.stroke >= 7);
    assert.ok(ctx.calls.fillText.includes("Time"));
    assert.ok(ctx.calls.fillText.includes("Amplitude"));
  });
});
