import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawChart } from "./chart-view.js";
import {
  formatCameraHint,
  moonPhaseLabel,
  normalizeBridgeSnapshot,
} from "./meadow-view.js";

function makeFakeCanvas(width = 420, height = 236) {
  const ops = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    closePath: () => ops.push(["closePath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    fill: () => ops.push(["fill"]),
    stroke: () => ops.push(["stroke"]),
    fillText: (text) => ops.push(["fillText", text]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    setLineDash: () => ops.push(["setLineDash"]),
  };
  return { width, height, getContext: () => ctx, ops };
}

describe("firefliesViews", () => {
  // Normalises raw 3D bridge JSON readouts into chart history and night-sky telemetry shapes.
  it("normalises 3d bridge readouts into snapshot and night sky telemetry", () => {
    const { snap, nightSky } = normalizeBridgeSnapshot({
      time: 40.2,
      r: 0.998,
      psi: 1.2,
      meanFreqHz: 1.01,
      lit: 180,
      count: 180,
      firelights: 7,
      ev100: -2.3,
      moonIllum: 0.998,
      moonAltDeg: 62.6,
      moonLux: 0.2,
      colorTempK: 4943,
      history: [
        [0, 0.1, 0.05, 1.0],
        [40.2, 0.998, 1.0, 1.01],
      ],
    });
    assert.equal(snap.lit, 180);
    assert.equal(snap.count, 180);
    assert.equal(snap.firelights, 7);
    assert.equal(snap.history.length, 2);
    assert.equal(snap.history[1].flashFraction, 1.0);
    assert.equal(nightSky.horizontalLux, 0.2);
    assert.equal(nightSky.ev100, -2.3);
  });

  // Formats camera interaction hints and moon-phase labels across eye-level, orbit, and lunar phases.
  it("formats camera hints and moon phase badges", () => {
    assert.ok(formatCameraHint(true).includes("Eye level"));
    assert.ok(formatCameraHint(false).includes("Hillside orbit"));
    assert.ok(moonPhaseLabel({ illuminatedFraction: 0.99, horizontalLux: 0.2 }).includes("Full moon"));
    assert.ok(moonPhaseLabel({ illuminatedFraction: 0.5, horizontalLux: 0.02 }).includes("Quarter moon"));
    assert.ok(moonPhaseLabel({ illuminatedFraction: 0.01, horizontalLux: 0.001 }).includes("New moon"));
    assert.equal(moonPhaseLabel(null), "Smoky Mountains · Moonlight");
  });

  // Draws the order parameter, lit fraction, and optional torch frequency series onto the chart canvas.
  it("draws synchrony chart with and without torch frequency overlay", () => {
    const canvas = makeFakeCanvas(420, 236);
    const snap = {
      history: [
        { t: 0.0, r: 0.1, flashFraction: 0.05, meanFreqHz: 1.0 },
        { t: 20.0, r: 0.98, flashFraction: 0.95, meanFreqHz: 0.82 },
      ],
    };

    drawChart(canvas, snap, { torch: true, torchPeriod: 1.22 });
    const texts = canvas.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("Order r(t)")));
    assert.ok(texts.some((t) => t.includes("Mean Hz")));

    const emptyCanvas = makeFakeCanvas(420, 236);
    drawChart(emptyCanvas, { history: [] }, { torch: false, torchPeriod: 1.2 });
    assert.ok(emptyCanvas.ops.some((o) => o[0] === "fillRect"));
  });
});
