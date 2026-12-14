import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  canvasPixelToWorld,
  computeIsoTransform,
  computeTopTransform,
  drawForestStand,
  pickNearestTree,
  projectIso,
  unprojectIsoGround,
} from "./stand-view.js";

describe("projectIso and unprojectIsoGround", () => {
  // Round-trips arbitrary ground-plane stand coordinates through isometric projection and inverse projection.
  it("round trips ground coordinates through isometric projection", () => {
    const tx = computeIsoTransform(800, 500, 60, 60);
    for (const [x, z] of [[0, 0], [30, 30], [12.5, 47.25], [60, 60]]) {
      const p = projectIso(tx, x, 0, z);
      const back = unprojectIsoGround(tx, p.sx, p.sy);
      assert.ok(Math.abs(back.x - x) < 1e-9, `expected x=${x}, got ${back.x}`);
      assert.ok(Math.abs(back.z - z) < 1e-9, `expected z=${z}, got ${back.z}`);
    }
  });

  // Positive height moves the projected screen point strictly upward toward smaller sy.
  it("moves elevated canopy tops upward on screen", () => {
    const tx = computeIsoTransform(800, 500, 60, 60);
    const ground = projectIso(tx, 30, 0, 30);
    const crown = projectIso(tx, 30, 32, 30);
    assert.equal(crown.sx, ground.sx);
    assert.ok(crown.sy < ground.sy);
  });
});

describe("canvasPixelToWorld", () => {
  // Maps top-down canvas center pixel back to the center of the stand extent.
  it("maps top view center pixel to stand midpoint", () => {
    const t = computeTopTransform(720, 450, 60, 60);
    const midPx = t.ox + 30 * t.scale;
    const midPy = t.oy + 30 * t.scale;
    const w = canvasPixelToWorld("top", 720, 450, 60, 60, midPx, midPy);
    assert.ok(Math.abs(w.x - 30) < 1e-9);
    assert.ok(Math.abs(w.z - 30) < 1e-9);
  });

  // Maps isometric canvas pixel back to ground world coordinates.
  it("maps isometric canvas pixel to world coordinates", () => {
    const tx = computeIsoTransform(720, 450, 60, 60);
    const p = projectIso(tx, 18, 0, 42);
    const w = canvasPixelToWorld("iso", 720, 450, 60, 60, p.sx, p.sy);
    assert.ok(Math.abs(w.x - 18) < 1e-9);
    assert.ok(Math.abs(w.z - 42) < 1e-9);
  });
});

describe("pickNearestTree", () => {
  // Returns null for empty buffers or points far from every tree.
  it("returns null when empty or outside picking distance", () => {
    assert.equal(pickNearestTree(null, 10, 10), null);
    assert.equal(pickNearestTree(new Float32Array(0), 10, 10), null);
    const buf = new Float32Array([10, 10, 20, 15, 2.5, 6, 1, 0.8, 25, 7]);
    assert.equal(pickNearestTree(buf, 50, 50, 5.5), null);
  });

  // Picks the taller overlapping canopy giant when two trees stand close together.
  it("prefers taller canopy tree when two crowns overlap at click point", () => {
    const buf = new Float32Array([
      20, 20, 12, 8.0, 1.5, 3.0, 1, 0.4, 10, 11,
      20.5, 20.5, 80, 38.0, 6.0, 12.0, 6, 0.95, 200, 99,
    ]);
    const picked = pickNearestTree(buf, 20.2, 20.2, 5.5);
    assert.ok(picked);
    assert.equal(picked.id, 99);
    assert.equal(picked.species, 6);
  });
});

describe("drawForestStand", () => {
  // Renders both isometric and top-down views with fallen logs without throwing ReferenceError.
  it("renders iso and top views with fallen logs without throwing", () => {
    const noop = () => {};
    const ctx = {
      save: noop,
      restore: noop,
      scale: noop,
      createLinearGradient: () => ({ addColorStop: noop }),
      fillRect: noop,
      strokeRect: noop,
      beginPath: noop,
      moveTo: noop,
      lineTo: noop,
      closePath: noop,
      fill: noop,
      stroke: noop,
      ellipse: noop,
      arc: noop,
      fillText: noop,
      globalAlpha: 1,
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      lineCap: "butt",
      font: "",
      textBaseline: "",
      textAlign: "",
    };
    const canvas = {
      width: 0,
      height: 0,
      clientWidth: 720,
      clientHeight: 450,
      getContext: () => ctx,
    };
    const origWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const common = {
        instances: new Float32Array([
          20, 20, 40, 25, 4, 9, 3, 0.9, 60, 1,
          35, 35, 70, 36, 6, 12, 6, 0.95, 180, 2,
        ]),
        fallen: new Float32Array([25, 25, 60, 30, 6, 220, 1.2, 55]),
        lightGrid: new Float32Array([0.8, 0.5, 0.4, 0.9]),
        gridNx: 2,
        gridNz: 2,
        extentX: 60,
        extentZ: 60,
        year: 230,
        hoverTree: { id: 2 },
      };
      drawForestStand(canvas, { ...common, viewMode: "iso" });
      drawForestStand(canvas, { ...common, viewMode: "top" });
      assert.equal(canvas.width, 720);
      assert.equal(canvas.height, 450);
    } finally {
      globalThis.window = origWindow;
    }
  });
});
