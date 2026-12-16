import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawFallTrajectory,
  splitTrajectorySeries,
  trajectoryBounds,
} from "./trajectory.js";

describe("splitTrajectorySeries", () => {
  // Returns an empty map for null, empty, or truncated flat trajectory buffers.
  it("returns empty map for null or short inputs", () => {
    assert.equal(splitTrajectorySeries(null).size, 0);
    assert.equal(splitTrajectorySeries(new Float32Array(0)).size, 0);
    assert.equal(splitTrajectorySeries(new Float32Array([1, 2, 3])).size, 0);
  });

  // Splits interleaved stride-4 Rust trajectory samples into per-series point arrays.
  it("groups stride-4 samples by rounded series id", () => {
    const flat = new Float32Array([
      0.0, 4.0, 0.45, 0.0,
      0.2, 3.2, -0.30, 0.0,
      0.0, 4.0, 0.55, 1.0,
      0.8, 2.5, 3.14, 1.0,
      1.5, 2.0, 12.0, 2.0,
    ]);
    const series = splitTrajectorySeries(flat);
    assert.equal(series.size, 3);
    assert.equal(series.get(0).length, 2);
    assert.equal(series.get(1).length, 2);
    assert.equal(series.get(2).length, 1);
    assert.ok(Math.abs(series.get(0)[1].x - 0.2) < 1e-5);
    assert.ok(Math.abs(series.get(1)[1].angle - 3.14) < 1e-5);
  });
});

describe("trajectoryBounds", () => {
  // Uses minimum default horizontal and vertical spans for narrow trajectories and pads wide downwind glides.
  it("computes padded bounds with default floor and wide downwind expansion", () => {
    const narrow = splitTrajectorySeries(new Float32Array([0, 2, 0, 0, 0.1, 1, 0, 0]));
    const bn = trajectoryBounds(narrow);
    assert.equal(bn.minY, 0);
    assert.ok(bn.minX < -1.2);
    assert.ok(bn.maxX > 1.2);
    assert.ok(bn.maxY >= 4.5);

    const wide = splitTrajectorySeries(new Float32Array([0, 4, 0, 2, 12, 0, 20, 2]));
    const bw = trajectoryBounds(wide);
    assert.ok(bw.maxX > 12);
    assert.ok(bw.minX < -1.2);
  });
});

describe("drawFallTrajectory", () => {
  // Renders background, grid, curves, and oriented markers for leaf and samara series without throwing.
  it("draws leaf flutter tumble and samara series onto a 2d canvas", () => {
    const ops = [];
    const ctx = {
      save: () => ops.push("save"),
      restore: () => ops.push("restore"),
      scale: () => ops.push("scale"),
      clearRect: () => ops.push("clearRect"),
      fillRect: () => ops.push("fillRect"),
      beginPath: () => ops.push("beginPath"),
      moveTo: () => ops.push("moveTo"),
      lineTo: () => ops.push("lineTo"),
      stroke: () => ops.push("stroke"),
      fill: () => ops.push("fill"),
      arc: () => ops.push("arc"),
      fillText: (t) => ops.push(["text", t]),
      setLineDash: () => ops.push("dash"),
    };
    const canvas = {
      clientWidth: 300,
      clientHeight: 150,
      width: 0,
      height: 0,
      getContext: (kind) => (kind === "2d" ? ctx : null),
    };
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 2 };
    try {
      drawFallTrajectory(null, new Float32Array(0));
      drawFallTrajectory(canvas, new Float32Array(0));
      assert.equal(canvas.width, 600);
      assert.equal(canvas.height, 300);

      ops.length = 0;
      const flat = new Float32Array([
        0, 4, 0.4, 0,
        0.5, 2, -0.3, 0,
        0, 4, 0.5, 1,
        1.2, 1, 6.2, 1,
        0, 4, 0.0, 2,
        4.5, 0, 30.0, 2,
      ]);
      drawFallTrajectory(canvas, flat);
      assert.ok(ops.includes("stroke"));
      assert.ok(ops.includes("arc"));
      assert.ok(ops.some((o) => Array.isArray(o) && o[0] === "text" && o[1] === "0 m"));
    } finally {
      globalThis.window = prevWindow;
    }
  });
});
