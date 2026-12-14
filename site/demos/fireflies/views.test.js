import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawChart } from "./chart-view.js";
import {
  drawFieldOverlays,
  drawFireflies,
  drawMeadow,
  drawNightSky,
  projectFirefly,
} from "./meadow-view.js";

function makeFakeCanvas(width = 720, height = 450) {
  const ops = [];
  const grad = () => ({ addColorStop: () => {} });
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    createLinearGradient: grad,
    createRadialGradient: grad,
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    closePath: () => ops.push(["closePath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    arc: (...a) => ops.push(["arc", ...a]),
    ellipse: (...a) => ops.push(["ellipse", ...a]),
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
  // Projects near fireflies lower and larger than far fireflies along perspective depth.
  it("projects 3d meadow coordinates with perspective scaling", () => {
    const far = projectFirefly(10, 1.0, -25, 60, 720, 450, 153);
    const near = projectFirefly(10, 1.0, 25, 60, 720, 450, 153);
    assert.ok(near.scale > far.scale);
    assert.ok(near.sy > far.sy);
    assert.ok(near.sx > far.sx);
  });

  // Draws the complete moonlit meadow with finite visibility ring, stone wall occluder, and torch beam.
  it("draws meadow scene with overlays firefly halos and torch beam", () => {
    const canvas = makeFakeCanvas(720, 450);
    const snap = {
      fieldSize: 60,
      torchFlash: 0.85,
      fireflies: [
        { x: -10, y: 1.2, z: -15, phase: 0.2, flash: 0.0, freqHz: 1.0 },
        { x: 10, y: 1.5, z: 12, phase: 0.9, flash: 0.95, freqHz: 1.0 },
      ],
    };
    const state = { radius: 9, occluder: true, torch: true, torchPeriod: 1.22 };
    const sky = { horizontalLux: 0.08, moonAltDeg: 28.0 };

    drawMeadow(canvas, snap, state, sky, 0.5);
    const texts = canvas.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("sight R = 9 m")));
    assert.ok(texts.some((t) => t.includes("Stone wall occluder")));
    assert.ok(texts.some((t) => t.includes("TORCH")));
    assert.ok(canvas.ops.some((o) => o[0] === "ellipse"));
  });

  // Exercises each meadow layer helper directly to verify sky, overlays, and firefly halos.
  it("draws night sky overlays and fireflies independently", () => {
    const skyCanvas = makeFakeCanvas(720, 450);
    drawNightSky(skyCanvas.getContext("2d"), 720, 450, 153, { horizontalLux: 0.1, moonAltDeg: 30 });
    assert.ok(skyCanvas.ops.some((o) => o[0] === "fillRect"));
    assert.ok(skyCanvas.ops.some((o) => o[0] === "arc"));

    const overlayCanvas = makeFakeCanvas(720, 450);
    const project = (x, y, z) => projectFirefly(x, y, z, 60, 720, 450, 153);
    drawFieldOverlays(
      overlayCanvas.getContext("2d"),
      720,
      450,
      153,
      { fieldSize: 60, torchFlash: 0.7 },
      { radius: 10, occluder: true, torch: true, torchPeriod: 1.2 },
      0.0,
      project,
    );
    assert.ok(overlayCanvas.ops.some((o) => o[0] === "ellipse"));

    const ffCanvas = makeFakeCanvas(720, 450);
    drawFireflies(
      ffCanvas.getContext("2d"),
      {
        fireflies: [
          { x: 0, y: 1.0, z: 0, phase: 0.5, flash: 0.9 },
          { x: 5, y: 1.0, z: -5, phase: 0.1, flash: 0.0 },
        ],
      },
      project,
    );
    const arcs = ffCanvas.ops.filter((o) => o[0] === "arc");
    assert.equal(arcs.length, 3);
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
