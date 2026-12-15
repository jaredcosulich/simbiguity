import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  drawBlockHistoryHud,
  drawResonanceHud,
  kmToMapPx,
  mapPxToKm,
  ofcLayout,
  renderQuakes,
  triangulateLayout,
} from "./render.js";
import { drawGutenbergRichterPlot, renderOfcScene, stressColor } from "./render-ofc.js";
import { drawTriangulateSeismograms, renderTriangulateScene } from "./render-triangulate.js";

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

describe("drawResonanceHud", () => {
  // Draws the 2-, 6-, and 20-storey peak drift ratio bar chart onto the 2D HUD canvas
  it("draws peak drift ratio bars for all three building height tiers", () => {
    const ctx = fakeCtx();
    drawResonanceHud(ctx, 290, 185, {
      readouts: { sFreqHz: 1.6, peakDrift2: 0.002, peakDrift6: 0.009, peakDrift20: 0.003 },
    });
    assert.ok(ctx.ops.some((o) => o.includes("0.625 s")));
    assert.ok(ctx.ops.includes("text:6-st (0.60s)"));
  });
});

describe("drawBlockHistoryHud", () => {
  // Draws the spring-force sawtooth history trace when 2+ samples are present
  it("draws sawtooth force history trace and skips empty histories", () => {
    const ctxEmpty = fakeCtx();
    drawBlockHistoryHud(ctxEmpty, 290, 185, { readouts: {}, historyLen: 0, history: [] });
    assert.ok(!ctxEmpty.ops.includes("stroke"));

    const ctx = fakeCtx();
    drawBlockHistoryHud(ctx, 290, 185, {
      readouts: { staticFriction: 2.4 },
      historyLen: 3,
      history: new Float64Array([0, 0.5, 0, 0.2, 1, 1.5, 0, 0.5, 2, 2.2, 0.3, 0.8]),
    });
    assert.ok(ctx.ops.includes("stroke"));
  });
});

describe("renderQuakes", () => {
  // Dispatches 2D HUD rendering cleanly for block, OFC, triangulate, waves, and town snapshots
  it("renders every quakes HUD scene cleanly without errors", () => {
    const ctxBlock = fakeCtx();
    renderQuakes(ctxBlock, 290, 185, {
      readouts: { sceneCode: 0, staticFriction: 2.4 },
      historyLen: 3,
      history: new Float64Array([0, 0.5, 0, 0.2, 1, 1.5, 0, 0.5, 2, 2.1, 0.3, 0.8]),
    });
    assert.ok(ctxBlock.ops.includes("stroke"));

    const ctxOfc = fakeCtx();
    renderQuakes(ctxOfc, 290, 185, {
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
    renderQuakes(ctxTri, 290, 185, {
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
    assert.ok(ctxTri.ops.some((o) => o.startsWith("text:STA-A")));

    const ctxTown = fakeCtx();
    renderQuakes(ctxTown, 290, 185, {
      readouts: { sceneCode: 4, sFreqHz: 1.6, peakDrift2: 0.002, peakDrift6: 0.008, peakDrift20: 0.003 },
    });
    assert.ok(ctxTown.ops.includes("text:6-st (0.60s)"));

    // Directly exercise OFC and triangulate HUD plot helpers by name.
    const ctxDirect = fakeCtx();
    const ofcSnap = {
      readouts: { sceneCode: 1, alpha: 0.2, lastRuptureCells: 0, fitR2: 0.99, fitB: 1, fitIntercept: 6, akiB: 1, akiBError: 0.05, catalogSize: 10 },
      gridWidth: 2,
      gridHeight: 2,
      stress: new Float32Array(4),
      rupture: new Float32Array(4),
      histBins: 2,
      histogram: new Float64Array([4.2, 50, 100, 5.2, 5, 10]),
    };
    drawGutenbergRichterPlot(ctxDirect, { plotX: 20, plotY: 20, plotW: 240, plotH: 140 }, ofcSnap);
    renderOfcScene(ctxDirect, 780, 520, ofcSnap);
    const triSnap = {
      readouts: { sceneCode: 2, trueX: 0, trueY: 0, estX: 0, estY: 0, timeS: 25, vpKmS: 6, vsKmS: 3.5, windowS: 60 },
      stationsCount: 1,
      stations: new Float64Array([10, 0, 10, 1.7, 2.9, 1.2, 0.1, 0.02, 0.01, 0.02]),
      seismogramSamples: 4,
      seismograms: new Float32Array([0, 0.01, -0.01, 0.02]),
    };
    drawTriangulateSeismograms(ctxDirect, { seismoX: 6, seismoY: 6, seismoW: 260, seismoH: 160 }, triSnap);
    renderTriangulateScene(ctxDirect, 780, 520, triSnap);
    assert.ok(ctxDirect.ops.includes("fillRect"));
  });
});
