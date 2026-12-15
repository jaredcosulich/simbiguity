import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  baseFuelColor,
  elevationBounds,
  paintGridPixels,
  renderWildfireCanvas,
} from "./render.js";

function makeSnapshot({ relief = false, wind = 4.0 } = {}) {
  const width = 12;
  const height = 10;
  const n = width * height;
  const heights = new Float64Array(n);
  const fuel = new Uint16Array(n).fill(1);
  const burn = new Uint8Array(n);
  const flame = new Float64Array(n);
  const arrival = new Float64Array(n).fill(Infinity);
  const windX = new Float64Array(n).fill(wind);
  const windZ = new Float64Array(n).fill(0);
  const moisture = new Float64Array(n).fill(0.06);

  if (relief) {
    for (let r = 0; r < height; r++) {
      for (let c = 0; c < width; c++) {
        heights[r * width + c] = c * 4.0;
      }
    }
  }
  // Firebreak, wet cell, burning cell, and burned scar cell.
  fuel[2] = 0;
  moisture[3] = 0.45;
  burn[4] = 1;
  flame[4] = 2.6;
  arrival[4] = 10;
  burn[5] = 2;
  arrival[5] = 4;

  return {
    width,
    height,
    cellSize: 4.0,
    heights,
    fuel,
    burn,
    flame,
    arrival,
    windX,
    windZ,
    moisture,
    readouts: { timeS: 20, deadMoisturePct: 6 },
  };
}

describe("wildfire renderer helpers", () => {
  // baseFuelColor returns distinct RGB tints for firebreak, grass, chaparral, and timber
  it("maps standard fuel codes to distinct RGB triples", () => {
    const nb = baseFuelColor(0);
    const grass = baseFuelColor(1);
    const shrub = baseFuelColor(4);
    const timber = baseFuelColor(10);
    assert.notDeepEqual(nb, grass);
    assert.notDeepEqual(grass, shrub);
    assert.notDeepEqual(shrub, timber);
    assert.deepEqual(baseFuelColor(102), grass);
    assert.deepEqual(baseFuelColor(145), shrub);
  });

  // elevationBounds detects flat terrain versus terrain with > 2 m vertical relief
  it("detects flat versus sloped terrain relief", () => {
    const flat = elevationBounds(new Float64Array([5, 5.5, 5.2]));
    assert.equal(flat.hasRelief, false);
    const hill = elevationBounds(new Float64Array([0, 12, 48]));
    assert.equal(hill.hasRelief, true);
    assert.equal(hill.hMin, 0);
    assert.equal(hill.hMax, 48);
  });

  // paintGridPixels fills RGBA pixels distinguishing active flame, charred scar, wet drop, and unburned fuel
  it("rasterizes flames, burned scar, wet drops, and contours into RGBA buffer", () => {
    const snap = makeSnapshot({ relief: true });
    const px = new Uint8ClampedArray(snap.width * snap.height * 4);
    paintGridPixels(px, snap, true);
    // Active flame cell (idx 4) should be hot bright orange/yellow.
    assert.equal(px[4 * 4], 255);
    assert.ok(px[4 * 4 + 1] > 140);
    assert.equal(px[4 * 4 + 3], 255);
    // Wet drop cell (idx 3) should shift toward blue relative to dry grass.
    assert.ok(px[3 * 4 + 2] > px[3 * 4]);
    // Burned scar cell (idx 5) should be darker than active flame.
    assert.ok(px[5 * 4] < px[4 * 4]);
  });

  // renderWildfireCanvas blits the terrain buffer and draws flame bloom, wind arrows, peak label, and scale bar
  it("renders wildfire snapshot onto a 2D canvas with bloom, wind arrows, peak, and scale bar", () => {
    const calls = { drawImage: 0, arc: 0, stroke: 0, fillText: [] };
    const grad = { addColorStop() {} };
    const ctx = {
      imageSmoothingEnabled: false,
      globalCompositeOperation: "source-over",
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      font: "",
      textAlign: "",
      textBaseline: "",
      clearRect() {},
      save() {},
      restore() {},
      drawImage() {
        calls.drawImage += 1;
      },
      createRadialGradient() {
        return grad;
      },
      beginPath() {},
      arc() {
        calls.arc += 1;
      },
      moveTo() {},
      lineTo() {},
      closePath() {},
      stroke() {
        calls.stroke += 1;
      },
      fill() {},
      fillRect() {},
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
      const canvas = { width: 640, height: 480, getContext: () => ctx };
      renderWildfireCanvas(canvas, makeSnapshot({ relief: true, wind: 6.0 }), { showWind: true });
      assert.equal(calls.drawImage, 1);
      assert.equal(calls.arc, 1);
      assert.ok(calls.stroke > 0);
      assert.ok(calls.fillText.includes("100 m"));
      assert.ok(calls.fillText.some((t) => t.startsWith("▲ ")));
    } finally {
      globalThis.document = prevDoc;
    }
  });
});
