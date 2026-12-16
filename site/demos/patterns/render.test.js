import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawAnimalSilhouette,
  drawDispersion,
  drawGrayScottMap,
  drawGridToCanvas,
  drawTailStrip,
  sampleBilinearTail,
  tailSpine,
} from "./render.js";

function makeMockCanvas(width, height) {
  const ops = [];
  let lastImage = null;
  const ctx = {
    imageSmoothingEnabled: false,
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    createImageData: (w, h) => ({ width: w, height: h, data: new Uint8ClampedArray(w * h * 4) }),
    putImageData: (img) => {
      lastImage = img;
      ops.push("putImageData");
    },
    clearRect: () => ops.push("clearRect"),
    fillRect: () => ops.push("fillRect"),
    drawImage: () => ops.push("drawImage"),
    save: () => ops.push("save"),
    restore: () => ops.push("restore"),
    beginPath: () => ops.push("beginPath"),
    closePath: () => ops.push("closePath"),
    moveTo: () => ops.push("moveTo"),
    lineTo: () => ops.push("lineTo"),
    quadraticCurveTo: () => ops.push("quadraticCurveTo"),
    ellipse: () => ops.push("ellipse"),
    arc: () => ops.push("arc"),
    clip: () => ops.push("clip"),
    fill: () => ops.push("fill"),
    stroke: () => ops.push("stroke"),
    setLineDash: () => ops.push("setLineDash"),
    fillText: (t) => ops.push(`text:${t}`),
    createLinearGradient: () => ({ addColorStop: () => {} }),
  };
  return {
    width,
    height,
    ops,
    get lastImage() {
      return lastImage;
    },
    getContext: () => ctx,
  };
}

describe("tail geometry and bilinear sampling", () => {
  // Evaluates the curving tail centerline spline monotonically from rump to raised tip.
  it("computes smooth tailSpine coordinates from base to tip", () => {
    const base = tailSpine(0);
    const mid = tailSpine(0.5);
    const tip = tailSpine(1);
    assert.equal(base.x, 244);
    assert.equal(tip.x, 356);
    assert.ok(mid.x > base.x && mid.x < tip.x);
    assert.ok(tip.y < base.y);
  });

  // Samples a 2D tapering tail grid bilinearly with clamping along x and periodic wrapping along y.
  it("interpolates and wraps sampleBilinearTail periodically around circumference", () => {
    const field = new Float64Array([0, 1, 2, 3, 4, 5, 6, 7]);
    const atBase = sampleBilinearTail(field, 4, 2, 0.0, 0.25);
    const atTip = sampleBilinearTail(field, 4, 2, 1.0, 0.25);
    assert.ok(Math.abs(atBase - 0.0) < 1e-12);
    assert.ok(Math.abs(atTip - 3.0) < 1e-12);
    const wrapped = sampleBilinearTail(field, 4, 2, 0.0, 1.25);
    assert.ok(Math.abs(wrapped - atBase) < 1e-12);
  });
});

describe("canvas renderers", () => {
  // Rasterizes a field onto an offscreen canvas and draws it onto the skin panel canvas.
  it("renders flat skin grid via drawGridToCanvas", () => {
    const prevDoc = globalThis.document;
    globalThis.document = { createElement: () => makeMockCanvas(4, 4) };
    try {
      const canvas = makeMockCanvas(32, 32);
      const field = new Float64Array(16).map((_, i) => i / 15);
      drawGridToCanvas(canvas, field, 4, 4, "leopard", false);
      assert.ok(canvas.ops.includes("clearRect"));
      assert.ok(canvas.ops.includes("drawImage"));
    } finally {
      globalThis.document = prevDoc;
    }
  });

  // Renders shaded tapering tail strip pixels and base/tip captions via drawTailStrip.
  it("renders shaded tapering tail strip via drawTailStrip", () => {
    const canvas = makeMockCanvas(80, 32);
    const field = new Float64Array(32).map((_, i) => (i % 4) / 3);
    drawTailStrip(canvas, field, 8, 4, "leopard", false);
    assert.ok(canvas.ops.includes("putImageData"));
    assert.ok(canvas.ops.includes("text:Wide tail base (spots)"));
    assert.ok(canvas.ops.includes("text:Narrow tail tip (rings)"));
    assert.equal(canvas.lastImage.data.length, 80 * 32 * 4);
  });

  // Draws the clipped animal silhouette filled with body texture and curving tapering tail segments.
  it("renders walking cat silhouette and tapering tail via drawAnimalSilhouette", () => {
    const canvas = makeMockCanvas(380, 256);
    const bodyCanvas = makeMockCanvas(64, 64);
    const tailField = new Float64Array(32).map((_, i) => (i % 8) / 7);
    drawAnimalSilhouette(canvas, bodyCanvas, tailField, 8, 4, "leopard", false);
    assert.ok(canvas.ops.includes("clip"));
    assert.ok(canvas.ops.includes("drawImage"));
    assert.ok(canvas.ops.includes("text:Body (wide 2D)"));
    assert.ok(canvas.ops.includes("text:Tail (tapering cylinder)"));
  });

  // Plots the dispersion curve, shaded Turing band, peak wavenumber label, and tail tip cutoff line.
  it("plots dispersion curve and tail cutoff via drawDispersion", () => {
    const canvas = makeMockCanvas(420, 216);
    const disp = new Float64Array([0.0, -0.2, 0.5, 0.14, 1.0, -0.1, 1.6, -0.4]);
    drawDispersion(canvas, disp, 4, {
      turingUnstable: true,
      kMin: 0.25,
      kMax: 0.85,
      kPeak: 0.49,
      maxGrowthRate: 0.14,
      tailTipCutoffK: 1.39,
    });
    assert.ok(canvas.ops.includes("setLineDash"));
    assert.ok(canvas.ops.includes("text:tail tip kθ"));
    assert.ok(canvas.ops.includes("text:k*=0.49"));
  });

  // Plots the Gray-Scott parameter map with Pearson landmarks and active crosshair ring.
  it("plots Pearson parameter map and active crosshair via drawGrayScottMap", () => {
    const canvas = makeMockCanvas(420, 222);
    drawGrayScottMap(canvas, 0.028, 0.062, true);
    assert.ok(canvas.ops.includes("text:Mitosis"));
    assert.ok(canvas.ops.includes("text:Giraffe"));
    assert.ok(canvas.ops.includes("arc"));
  });
});
