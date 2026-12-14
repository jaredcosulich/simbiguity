import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  clientToLandscapeUv,
  drawSpatialMap,
  spatialChartMeta,
} from "./spatial-map.js";

describe("clientToLandscapeUv", () => {
  // Maps pointer coordinates inside a bounding rect to clamped normalized landscape u v with north at v equals 1.
  it("converts client coordinates with inverted vertical axis and clamps edges", () => {
    const rect = { left: 100, top: 50, width: 200, height: 100 };
    assert.deepEqual(clientToLandscapeUv(100, 50, rect), { u: 0, v: 1 });
    assert.deepEqual(clientToLandscapeUv(300, 150, rect), { u: 1, v: 0 });
    assert.deepEqual(clientToLandscapeUv(200, 100, rect), { u: 0.5, v: 0.5 });
    assert.deepEqual(clientToLandscapeUv(-50, 999, rect), { u: 0, v: 0 });
    assert.deepEqual(clientToLandscapeUv(999, -50, rect), { u: 1, v: 1 });
  });

  // Returns null when the canvas rect is missing or has zero width or height.
  it("returns null for degenerate or missing bounding rects", () => {
    assert.equal(clientToLandscapeUv(10, 10, null), null);
    assert.equal(clientToLandscapeUv(10, 10, { left: 0, top: 0, width: 0, height: 100 }), null);
    assert.equal(clientToLandscapeUv(10, 10, { left: 0, top: 0, width: 100, height: 0 }), null);
  });
});

describe("spatialChartMeta", () => {
  // Returns distinct secondary plot titles and legends for invasion migration spirals and refuge presets.
  it("returns contextual titles and legend labels per spatial preset", () => {
    const inv = spatialChartMeta("invasion");
    assert.ok(inv.secondaryPlotTitle.includes("Wave front"));
    assert.equal(inv.secondaryLegendB, "");

    const mig = spatialChartMeta("migration");
    assert.ok(mig.secondaryPlotTitle.includes("grazing"));
    assert.ok(mig.secondaryLegendB.includes("grazing"));

    const sp = spatialChartMeta("spirals");
    assert.ok(sp.secondaryPlotTitle.includes("Phase plane"));
    assert.ok(sp.secondaryLegendA.includes("Spatial"));

    const ref = spatialChartMeta("refuge");
    assert.deepEqual(ref, sp);
  });
});

describe("drawSpatialMap", () => {
  // Guard clauses return safely when canvas rgba buffer or 2d context is missing or undersized.
  it("ignores null canvas empty buffers or short rgba slices safely", () => {
    assert.doesNotThrow(() => drawSpatialMap(null, new Uint8ClampedArray(16), {}));
    const fakeCanvas = { getContext: () => null };
    assert.doesNotThrow(() => drawSpatialMap(fakeCanvas, new Uint8ClampedArray(0), { grid_nx: 2, grid_nz: 2 }));
    assert.doesNotThrow(() => drawSpatialMap(fakeCanvas, new Uint8ClampedArray(4), { grid_nx: 2, grid_nz: 2 }));
    assert.doesNotThrow(() => drawSpatialMap(fakeCanvas, new Uint8ClampedArray(16), { grid_nx: 2, grid_nz: 2 }));
  });
});
