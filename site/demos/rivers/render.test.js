import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  rasterizeField,
  renderRiverCanvas,
  sampleFlowArrows,
  terrainRgb,
  waterRgba,
} from "./render.js";

describe("rivers renderer helpers", () => {
  // terrainRgb produces valid RGB channels across elevation and shading ranges
  it("maps dry terrain elevation and hillshade to valid RGB triples", () => {
    const low = terrainRgb(0, 0, 10, 0.2);
    const high = terrainRgb(10, 0, 10, 0.9);
    for (const c of [...low, ...high]) {
      assert.ok(Number.isInteger(c) && c >= 0 && c <= 255);
    }
    assert.ok(high[0] > low[0], "lit highland should be brighter than shaded lowland");
  });

  // waterRgba returns transparent for dry cells and distinct hues for depth vs supercritical Froude
  it("maps dry cells transparent and distinguishes subcritical vs supercritical Froude colors", () => {
    assert.deepEqual(waterRgba(0.0, 0.0, "depth"), [0, 0, 0, 0]);
    const deep = waterRgba(2.0, 0.4, "depth");
    assert.ok(deep[2] > deep[0] && deep[3] > 0.8);

    const sub = waterRgba(1.0, 0.3, "froude");
    const sup = waterRgba(0.5, 2.5, "froude");
    assert.ok(sub[2] > sub[0], "subcritical Froude is cool blue");
    assert.ok(sup[0] > sup[2], "supercritical Froude is warm crimson/amber");
  });

  // rasterizeField outputs opaque RGBA pixels of length width * height * 4
  it("rasterizes a river snapshot into an RGBA buffer", () => {
    const snap = {
      width: 3,
      height: 2,
      cellSize: 1.0,
      bed: new Float64Array([2, 1, 0, 2, 1, 0]),
      depth: new Float64Array([0, 0.5, 1.5, 0, 0.5, 1.5]),
      froude: new Float64Array([0, 0.5, 2.2, 0, 0.5, 2.2]),
    };
    const depthBuf = rasterizeField(snap, "depth");
    const froudeBuf = rasterizeField(snap, "froude");
    assert.equal(depthBuf.length, 3 * 2 * 4);
    assert.equal(froudeBuf.length, 3 * 2 * 4);
    assert.equal(depthBuf[3], 255);
    // Supercritical cell (idx 2) should be redder in Froude overlay than in depth overlay.
    assert.ok(froudeBuf[2 * 4] > depthBuf[2 * 4]);
  });

  // sampleFlowArrows skips dry and stagnant cells and returns scaled velocity arrows for flowing cells
  it("samples flow arrows only for wet moving cells", () => {
    const snap = {
      width: 4,
      height: 4,
      depth: new Float64Array(16).fill(0),
      vx: new Float64Array(16).fill(0),
      vz: new Float64Array(16).fill(0),
      froude: new Float64Array(16).fill(0),
    };
    // Wet flowing cell at (1, 1) -> idx 5 (stride 2 hits (1,1), (3,1), (1,3), (3,3)).
    snap.depth[5] = 1.0;
    snap.vx[5] = 3.0;
    snap.vz[5] = 0.0;
    snap.froude[5] = 0.95;

    const arrows = sampleFlowArrows(snap, 400, 400, 2);
    assert.equal(arrows.length, 1);
    assert.ok(arrows[0].dx > 0);
    assert.equal(arrows[0].dy, 0);
    assert.equal(arrows[0].speed, 3.0);
  });

  // renderRiverCanvas blits rasterized pixels and draws flow arrows and the color legend
  it("renders river snapshots onto a 2D canvas context with arrows and legend", () => {
    const calls = { drawImage: 0, stroke: 0, fillText: [] };
    const grad = { addColorStop() {} };
    const ctx = {
      imageSmoothingEnabled: false,
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      lineCap: "",
      lineJoin: "",
      font: "",
      textAlign: "",
      textBaseline: "",
      clearRect() {},
      save() {},
      restore() {},
      drawImage() {
        calls.drawImage += 1;
      },
      beginPath() {},
      roundRect() {},
      fill() {},
      moveTo() {},
      lineTo() {},
      stroke() {
        calls.stroke += 1;
      },
      fillRect() {},
      createLinearGradient() {
        return grad;
      },
      fillText(text) {
        calls.fillText.push(text);
      },
    };
    const offCtx = {
      createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
      putImageData() {},
    };
    const prevDoc = globalThis.document;
    globalThis.document = {
      createElement: () => ({ width: 0, height: 0, getContext: () => offCtx }),
    };
    try {
      const canvas = { width: 320, height: 240, getContext: () => ctx };
      const snap = {
        width: 4,
        height: 4,
        cellSize: 1.0,
        bed: new Float64Array(16).fill(1.0),
        depth: new Float64Array(16).fill(1.2),
        vx: new Float64Array(16).fill(2.0),
        vz: new Float64Array(16).fill(0.0),
        froude: new Float64Array(16).fill(1.5),
      };
      renderRiverCanvas(canvas, snap, { overlay: "froude", arrows: true });
      assert.equal(calls.drawImage, 1);
      assert.ok(calls.stroke > 0, "expected flow arrows to stroke");
      assert.ok(calls.fillText.includes("Fr 0"), "expected Froude legend label");
    } finally {
      globalThis.document = prevDoc;
    }
  });
});
