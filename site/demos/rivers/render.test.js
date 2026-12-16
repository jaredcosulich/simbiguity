import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { renderProfileCanvas, sampleCenterlineProfile } from "./render.js";

describe("sampleCenterlineProfile", () => {
  // sampleCenterlineProfile extracts centerline bed, water surface, and Froude elevations cleanly
  it("extracts centerline bed water surface and Froude arrays", () => {
    const snap = {
      width: 4,
      height: 3,
      cellSize: 2.0,
      bed: new Float64Array([
        0, 0, 0, 0,
        2.0, 1.5, 1.0, 0.5,
        0, 0, 0, 0,
      ]),
      depth: new Float64Array([
        0, 0, 0, 0,
        0.5, 0.3, 1.2, 1.0,
        0, 0, 0, 0,
      ]),
      froude: new Float64Array([
        0, 0, 0, 0,
        0.4, 1.8, 0.6, 0.3,
        0, 0, 0, 0,
      ]),
    };

    const profile = sampleCenterlineProfile(snap);
    assert.deepEqual(profile.xMeters, [0, 2, 4, 6]);
    assert.deepEqual(profile.bed, [2.0, 1.5, 1.0, 0.5]);
    assert.deepEqual(profile.surface, [2.5, 1.8, 2.2, 1.5]);
    assert.deepEqual(profile.froude, [0.4, 1.8, 0.6, 0.3]);
    assert.equal(profile.minElev, 0.5);
    assert.equal(profile.maxElev, 2.5);
  });

  // sampleCenterlineProfile returns safe empty arrays for missing or empty snapshots
  it("handles missing or zero-sized snapshots safely", () => {
    const empty = sampleCenterlineProfile(null);
    assert.deepEqual(empty.bed, []);
    assert.equal(empty.minElev, 0);
    assert.equal(empty.maxElev, 1);
  });

  // sampleCenterlineProfile clamps negative or non-finite depths to zero above the bed
  it("clamps negative and non-finite depths to zero", () => {
    const profile = sampleCenterlineProfile({
      width: 2,
      height: 1,
      cellSize: 1.0,
      bed: new Float64Array([1.0, 1.0]),
      depth: new Float64Array([-0.4, Number.NaN]),
      froude: new Float64Array([0, 0]),
    });
    assert.deepEqual(profile.surface, [1.0, 1.0]);
    assert.ok(profile.maxElev > profile.minElev);
  });
});

describe("renderProfileCanvas", () => {
  // renderProfileCanvas draws bed, water fill, supercritical surface segments, and title label
  it("draws bed water fill and supercritical surface highlights onto a 2D canvas", () => {
    const strokes = [];
    const labels = [];
    let fills = 0;
    const ctx = {
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      font: "",
      clearRect() {},
      fillRect() {},
      beginPath() {},
      moveTo() {},
      lineTo() {},
      closePath() {},
      fill() {
        fills += 1;
      },
      stroke() {
        strokes.push(this.strokeStyle);
      },
      fillText(text) {
        labels.push(text);
      },
    };
    const canvas = { width: 250, height: 110, getContext: () => ctx };
    const snap = {
      width: 4,
      height: 3,
      cellSize: 1.0,
      bed: new Float64Array(12).fill(1.0),
      depth: new Float64Array(12).fill(0.8),
      froude: new Float64Array([0.3, 0.3, 0.3, 0.3, 0.4, 1.6, 0.5, 0.4, 0.3, 0.3, 0.3, 0.3]),
    };

    renderProfileCanvas(canvas, snap);
    assert.equal(fills, 2);
    assert.ok(strokes.includes("#f8d464"), "expected gold supercritical highlight");
    assert.ok(strokes.includes("#8ce6ff"), "expected cyan subcritical surface");
    assert.ok(labels.length > 0);
  });

  // renderProfileCanvas safely no-ops when canvas or 2D context is absent
  it("no-ops safely when canvas or context is missing", () => {
    assert.doesNotThrow(() => renderProfileCanvas(null, {}));
    assert.doesNotThrow(() => renderProfileCanvas({ getContext: () => null }, {}));
  });
});
