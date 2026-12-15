import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { kmToMapPx, mapPxToKm, ofcLayout, renderQuakes, triangulateLayout } from "./render.js";
import { drawSpring, renderBlockScene } from "./render-block.js";
import { renderOfcScene, stressColor } from "./render-ofc.js";
import { renderTriangulateScene } from "./render-triangulate.js";
import { renderWavesScene } from "./render-waves.js";

function fakeCtx() {
  const ops = [];
  return {
    ops,
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    lineJoin: "miter",
    globalAlpha: 1,
    font: "",
    textAlign: "left",
    clearRect() {
      ops.push("clearRect");
    },
    fillRect() {
      ops.push("fillRect");
    },
    strokeRect() {
      ops.push("strokeRect");
    },
    beginPath() {
      ops.push("beginPath");
    },
    closePath() {},
    moveTo() {},
    lineTo() {},
    rect() {},
    clip() {},
    arc() {
      ops.push("arc");
    },
    fill() {
      ops.push("fill");
    },
    stroke() {
      ops.push("stroke");
    },
    save() {},
    restore() {},
    setLineDash() {},
    fillText(txt) {
      ops.push(`text:${txt}`);
    },
  };
}

describe("Quakes layout transforms", () => {
  // Round-trips km coordinates to map pixels and rejects clicks outside the map frame
  it("converts triangulate map coordinates cleanly and returns null outside bounds", () => {
    const layout = triangulateLayout(780, 520);
    const px = kmToMapPx(25, -40, layout);
    const back = mapPxToKm(px.px, px.py, layout);
    assert.ok(Math.abs(back.xKm - 25) < 1e-9);
    assert.ok(Math.abs(back.yKm - -40) < 1e-9);
    assert.equal(mapPxToKm(0, 0, layout), null);

    const ofc = ofcLayout(780, 520);
    assert.ok(ofc.gridSize > 100 && ofc.plotW > 100);
    assert.ok(stressColor(0.95, 0.8).startsWith("rgb("));
  });
});

describe("renderQuakes", () => {
  // Renders single block, chain, OFC, triangulate, and waves snapshots cleanly onto Canvas 2D
  it("renders every quakes scene cleanly without errors", () => {
    const ctxSingle = fakeCtx();
    renderQuakes(ctxSingle, 780, 520, {
      readouts: { sceneCode: 0, driverPos: 1.0, staticFriction: 2.4, dynamicFriction: 1.0, timeS: 4.0 },
      blocksCount: 1,
      blocks: new Float64Array([0.5, 0.2, 2.1, 2.4, 1.0]),
      historyLen: 3,
      history: new Float64Array([0, 0.5, 0, 0.2, 1, 1.5, 0, 0.5, 2, 2.1, 0.3, 0.8]),
    });
    assert.ok(ctxSingle.ops.includes("text:SLIP!"));

    const ctxChain = fakeCtx();
    renderQuakes(ctxChain, 780, 520, {
      readouts: { sceneCode: 0, driverPos: 1.0, staticFriction: 2.2, dynamicFriction: 0.85, timeS: 2.0 },
      blocksCount: 3,
      blocks: new Float64Array([0, 0, 1.0, 2.2, 0, 0.2, 0.3, 2.1, 2.2, 1, 0, 0, 0.9, 2.2, 0]),
      historyLen: 2,
      history: new Float64Array([0, 1.0, 0, 0, 1, 2.1, 0.3, 0.2]),
    });
    assert.ok(ctxChain.ops.includes("stroke"));

    const ctxOfc = fakeCtx();
    renderQuakes(ctxOfc, 780, 520, {
      readouts: {
        sceneCode: 1,
        alpha: 0.2,
        lastRuptureCells: 12,
        lastEpicentreX: 2,
        lastEpicentreY: 2,
        fitR2: 0.99,
        fitB: 1.0,
        fitIntercept: 7.0,
        akiB: 1.0,
        akiBError: 0.02,
        catalogSize: 3000,
      },
      gridWidth: 4,
      gridHeight: 4,
      stress: new Float32Array(16).fill(0.7),
      rupture: new Float32Array(16).fill(0.5),
      histBins: 2,
      histogram: new Float64Array([4.2, 100, 500, 5.2, 10, 50]),
    });
    assert.ok(ctxOfc.ops.some((o) => o.startsWith("text:Aki b =")));

    const ctxTri = fakeCtx();
    renderQuakes(ctxTri, 780, 520, {
      readouts: {
        sceneCode: 2,
        trueX: 18,
        trueY: -12,
        estX: 18,
        estY: -12,
        timeS: 25,
        vpKmS: 6.0,
        vsKmS: 3.5,
        windowS: 60,
      },
      stationsCount: 3,
      stations: new Float64Array([
        -72, 56, 112, 18.7, 32, 13.3, 0.02, 0.01, 0.01, 0.01,
        82, 48, 87, 14.5, 24.9, 10.4, 0.03, 0.01, 0.01, 0.01,
        -24, -78, 78, 13.0, 22.3, 9.3, 0.04, 0.02, 0.01, 0.01,
      ]),
      seismogramSamples: 4,
      seismograms: new Float32Array(12).fill(0.01),
    });
    assert.ok(ctxTri.ops.includes("text:STA-A"));

    const ctxWaves = fakeCtx();
    renderQuakes(ctxWaves, 780, 520, {
      readouts: { sceneCode: 3, magnitude: 6.2, timeS: 30, vpKmS: 6.0, vsKmS: 3.5, windowS: 90 },
      stationsCount: 4,
      stations: new Float64Array([
        10, 0, 10, 1.7, 2.9, 1.2, 0.25, 0.1, 0.05, 0.1,
        40, 0, 40, 6.7, 11.4, 4.7, 0.06, 0.03, 0.02, 0.03,
        100, 0, 100, 16.7, 28.6, 11.9, 0.015, 0.01, 0.005, 0.01,
        200, 0, 200, 33.3, 57.1, 23.8, 0.004, 0.002, 0.001, 0.002,
      ]),
      seismogramSamples: 4,
      seismograms: new Float32Array(16).fill(0.02),
    });
    assert.ok(ctxWaves.ops.includes("text:Joyner–Boore (1981) PGV attenuation"));

    // Directly exercise per-scene renderers and spring helper by name.
    const ctxDirect = fakeCtx();
    drawSpring(ctxDirect, 10, 20, 110, 20, 8, 6, "#fbbf24", 2);
    renderBlockScene(ctxDirect, 780, 520, {
      readouts: { sceneCode: 0, driverPos: 0.5, staticFriction: 2.4, dynamicFriction: 1.0, timeS: 1.0 },
      blocksCount: 1,
      blocks: new Float64Array([0.1, 0, 1.0, 2.4, 0]),
      historyLen: 0,
      history: new Float64Array(0),
    });
    renderOfcScene(ctxDirect, 780, 520, {
      readouts: { sceneCode: 1, alpha: 0.2, lastRuptureCells: 0, fitR2: 0, fitB: 0, akiB: 1, akiBError: 0.05, catalogSize: 10 },
      gridWidth: 2,
      gridHeight: 2,
      stress: new Float32Array(4),
      rupture: new Float32Array(4),
      histBins: 0,
      histogram: new Float64Array(0),
    });
    renderTriangulateScene(ctxDirect, 780, 520, {
      readouts: { sceneCode: 2, trueX: 0, trueY: 0, estX: 0, estY: 0, timeS: 5, vpKmS: 6, vsKmS: 3.5, windowS: 60 },
      stationsCount: 0,
      stations: new Float64Array(0),
      seismogramSamples: 0,
      seismograms: new Float32Array(0),
    });
    renderWavesScene(ctxDirect, 780, 520, {
      readouts: { sceneCode: 3, magnitude: 6.0, timeS: 5, vpKmS: 6, vsKmS: 3.5, windowS: 90 },
      stationsCount: 0,
      stations: new Float64Array(0),
      seismogramSamples: 0,
      seismograms: new Float32Array(0),
    });
    assert.ok(ctxDirect.ops.includes("stroke"));
  });
});
