import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawFoamPlot, drawNewtonStrip, writeReadouts } from "./readouts.js";

function makeCanvas() {
  const ops = [];
  const gradStops = [];
  const ctx = {
    clearRect: (...a) => ops.push(["clearRect", a]),
    createLinearGradient: () => ({
      addColorStop: (stop, color) => gradStops.push([stop, color]),
    }),
    fillRect: (...a) => ops.push(["fillRect", a]),
    strokeRect: (...a) => ops.push(["strokeRect", a]),
    fillText: (...a) => ops.push(["fillText", a]),
    beginPath: () => ops.push(["beginPath"]),
    moveTo: (...a) => ops.push(["moveTo", a]),
    lineTo: (...a) => ops.push(["lineTo", a]),
    closePath: () => ops.push(["closePath"]),
    stroke: () => ops.push(["stroke"]),
    fill: () => ops.push(["fill"]),
  };
  return {
    width: 300,
    height: 112,
    ops,
    gradStops,
    getContext: (kind) => (kind === "2d" ? ctx : null),
  };
}

function makeDoc() {
  const readoutsEl = { innerHTML: "" };
  const newtonBox = { hidden: false };
  const foamBox = { hidden: true };
  const newtonStrip = makeCanvas();
  const foamPlot = makeCanvas();
  const map = {
    readouts: readoutsEl,
    "newton-box": newtonBox,
    "foam-plot-box": foamBox,
    "newton-strip": newtonStrip,
    "foam-plot": foamPlot,
  };
  return {
    getElementById: (id) => map[id] ?? null,
    els: map,
  };
}

describe("writeReadouts", () => {
  // Formats bubble readouts, toggles Newton strip visibility, and hides the foam plot.
  it("renders bubble readouts and draws the Newton strip", () => {
    const doc = makeDoc();
    writeReadouts(doc, {
      scene: "bubble",
      ruptured: false,
      isBlack: true,
      capThicknessNm: 30,
      minThicknessNm: 30,
      blackFilmFloorNm: 30,
      laplacePressurePa: 5.0,
      timeS: 42.5,
      timeToBlackS: 38.0,
      newtonStrip: [[0, 0, 0, 0], [1500, 180, 180, 190]],
    });
    assert.match(doc.els.readouts.innerHTML, /Black film/);
    assert.match(doc.els.readouts.innerHTML, /5\.00 Pa/);
    assert.equal(doc.els["newton-box"].hidden, false);
    assert.equal(doc.els["foam-plot-box"].hidden, true);
    assert.equal(doc.els["newton-strip"].gradStops.length, 2);
  });

  // Formats catenoid, plateau, and foam readouts and draws the foam mean-area plot.
  it("renders catenoid plateau and foam scene readouts", () => {
    const doc = makeDoc();
    writeReadouts(doc, {
      scene: "catenoid",
      pinched: true,
      ratio: 1.4,
      criticalRatio: 1.325,
      neckRatio: 0,
      analyticNeckRatio: null,
      area: 6.28,
      twoDiscsArea: 6.2832,
      goldschmidtRatio: 1.055,
    });
    assert.match(doc.els.readouts.innerHTML, /Snapped/);

    writeReadouts(doc, {
      scene: "plateau",
      filmAngleDeg: 120.0,
      targetFilmDeg: 120.0,
      borderAngleDeg: 109.5,
      targetBorderDeg: 109.47,
      area: 0.42,
      relaxSteps: 480,
    });
    assert.match(doc.els.readouts.innerHTML, /120\.0°/);

    writeReadouts(doc, {
      scene: "foam",
      aliveCells: 22,
      meanArea: 1.636,
      shrinkingCount: 6,
      hexCount: 10,
      growingCount: 6,
      t1Swaps: 14,
      t2Vanished: 14,
      timeS: 6.4,
      areaHistory: [[0, 1.0], [3.2, 1.3], [6.4, 1.636]],
    });
    assert.equal(doc.els["foam-plot-box"].hidden, false);
    assert.equal(doc.els["newton-box"].hidden, true);
    assert.ok(doc.els["foam-plot"].ops.some(([op]) => op === "lineTo"));
  });
});

describe("drawNewtonStrip", () => {
  // Safely ignores null canvas or empty strip inputs without throwing.
  it("handles empty strip and null canvas gracefully", () => {
    assert.doesNotThrow(() => drawNewtonStrip(null, [], 100));
    const c = makeCanvas();
    drawNewtonStrip(c, [], 100);
    assert.equal(c.ops.length, 0);
  });
});

describe("drawFoamPlot", () => {
  // Draws axes even when history is empty and skips null canvases safely.
  it("draws axes for empty history and tolerates null canvas", () => {
    assert.doesNotThrow(() => drawFoamPlot(null, []));
    const c = makeCanvas();
    drawFoamPlot(c, []);
    assert.ok(c.ops.some(([op]) => op === "stroke"));
  });
});
