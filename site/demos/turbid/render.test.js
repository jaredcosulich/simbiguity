import assert from "node:assert/strict";
import { test } from "node:test";

import { drawReflectanceCurve, drawSlabCrossSection } from "./render-slab.js";
import { drawHeadLayers, drawHeadSpectra } from "./render-head.js";
import { drawFingerCandle, drawMaterialsGlow } from "./render-hand.js";

function makeMockCanvas(width = 520, height = 265) {
  const ops = [];
  const texts = [];
  const grad = { addColorStop() {} };
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    setTransform() { ops.push("setTransform"); },
    clearRect() { ops.push("clearRect"); },
    fillRect() { ops.push("fillRect"); },
    strokeRect() { ops.push("strokeRect"); },
    rect() { ops.push("rect"); },
    beginPath() { ops.push("beginPath"); },
    closePath() { ops.push("closePath"); },
    moveTo() {},
    lineTo() {},
    quadraticCurveTo() { ops.push("quadraticCurveTo"); },
    arc() { ops.push("arc"); },
    ellipse() { ops.push("ellipse"); },
    clip() {},
    save() {},
    restore() {},
    translate() {},
    rotate() {},
    setLineDash() {},
    stroke() { ops.push("stroke"); },
    fill() { ops.push("fill"); },
    fillText(t) { texts.push(String(t)); },
    createLinearGradient() { return grad; },
    createRadialGradient() { return grad; },
  };
  return {
    clientWidth: width,
    clientHeight: height,
    width: 0,
    height: 0,
    getContext() { return ctx; },
    ops,
    texts,
  };
}

function withWindow(fn) {
  const prev = globalThis.window;
  globalThis.window = { devicePixelRatio: 1 };
  try {
    fn();
  } finally {
    if (prev === undefined) delete globalThis.window;
    else globalThis.window = prev;
  }
}

// Verifies slab cross-section and radial reflectance plots draw banana traces and detector labels.
test("drawSlabCrossSection_and_drawReflectanceCurve_render_banana_traces_and_curves", () => {
  withWindow(() => {
    const slabData = {
      summary: { bananaNx: 4, bananaNz: 3 },
      banana: Float64Array.from([0.1, 0.6, 0.9, 0.2, 0.05, 0.8, 0.5, 0.1, 0.0, 0.3, 0.2, 0.0]),
      traces: [
        { outcome: "reflected", exitWeight: 0.8, points: Float64Array.from([0, 0, 5, 2, 12, 0]) },
        { outcome: "absorbed", exitWeight: 0.0, points: Float64Array.from([0, 0, 2, 4]) },
      ],
      radial: [
        { rhoMm: 4, diffusion: 2e-3, monteCarlo: 1.9e-3 },
        { rhoMm: 15, diffusion: 2e-5, monteCarlo: 2.1e-5 },
        { rhoMm: 30, diffusion: 5e-7, monteCarlo: 4.8e-7 },
      ],
    };

    const cross = makeMockCanvas();
    drawSlabCrossSection(cross, slabData, 25);
    assert.ok(cross.texts.includes("Source"));
    assert.ok(cross.texts.some((t) => t.includes("Detector (25 mm)")));
    assert.ok(cross.ops.includes("stroke"));

    const curve = makeMockCanvas();
    drawReflectanceCurve(curve, slabData, 25);
    assert.ok(curve.ops.includes("arc"));
    assert.ok(curve.texts.includes("20 mm"));
  });
});

// Verifies head-layer paths and HbO2/HbR spectra plots draw gauges and the 797 nm isosbestic marker.
test("drawHeadLayers_and_drawHeadSpectra_render_channels_gauges_and_isosbestic_marker", () => {
  withWindow(() => {
    const headData = {
      summary: {
        shortRhoMm: 8,
        longRhoMm: 30,
        diLong760Pct: 0.64,
        diLong850Pct: -2.38,
        isosbesticNm: 797.0,
      },
      spectra: [
        { wavelengthNm: 650, hbo2: 368, hbr: 3750 },
        { wavelengthNm: 760, hbo2: 586, hbr: 1548.5 },
        { wavelengthNm: 800, hbo2: 816, hbr: 761.7 },
        { wavelengthNm: 850, hbo2: 1058, hbr: 691.3 },
      ],
    };

    const layers = makeMockCanvas();
    drawHeadLayers(layers, headData);
    assert.ok(layers.ops.includes("quadraticCurveTo"));
    assert.ok(layers.texts.some((t) => t.includes("▲ +0.64% intensity")));
    assert.ok(layers.texts.some((t) => t.includes("▼ -2.38% intensity")));

    const spectra = makeMockCanvas();
    drawHeadSpectra(spectra, headData);
    assert.ok(spectra.texts.some((t) => t.includes("Iso 797")));
    assert.ok(spectra.ops.includes("stroke"));
  });
});

// Verifies finger-candle transmission and three-material glow plots render photon paths and swatches.
test("drawFingerCandle_and_drawMaterialsGlow_render_candle_paths_and_three_materials", () => {
  withWindow(() => {
    const handData = {
      summary: {
        thicknessMm: 10,
        transmittanceRgb: [0.0415, 0.0007, 0.000001],
        candleGlowRgb: [0.0415, 0.0003, 0.0000001],
      },
      channelTraces: [
        [{ outcome: "transmitted", exitWeight: 0.5, points: Float64Array.from([0, 0, 1, 5, 2, 10]) }],
        [{ outcome: "absorbed", exitWeight: 0.0, points: Float64Array.from([0, 0, 0.5, 3]) }],
        [{ outcome: "absorbed", exitWeight: 0.0, points: Float64Array.from([0, 0, 0.2, 1]) }],
      ],
      materials: [
        { name: "Milk", meanFreePathMm: [10.9, 6.6, 2.5], profile: [{ rhoMm: 1, rgb: [0.05, 0.04, 0.02] }] },
        { name: "Marble", meanFreePathMm: [8.5, 5.6, 4.0], profile: [{ rhoMm: 1, rgb: [0.04, 0.04, 0.03] }] },
        { name: "Skin", meanFreePathMm: [3.67, 1.37, 0.68], profile: [{ rhoMm: 1, rgb: [0.03, 0.01, 0.003] }] },
      ],
    };

    const finger = makeMockCanvas();
    drawFingerCandle(finger, handData);
    assert.ok(finger.texts.includes("Candle"));
    assert.ok(finger.texts.includes("Finger slab (10 mm)"));

    const mats = makeMockCanvas();
    drawMaterialsGlow(mats, handData);
    assert.ok(mats.texts.includes("Milk"));
    assert.ok(mats.texts.includes("Marble"));
    assert.ok(mats.texts.includes("Skin"));
    assert.ok(mats.ops.includes("arc"));
  });
});
