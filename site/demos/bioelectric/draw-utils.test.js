import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bilinearSampleGrid,
  divergingColor,
  drawArrow,
  drawColorbar,
  gridMaxAbs,
} from "./draw-utils.js";
import { drawTopoplot } from "./head-renderer.js";
import { drawEcgStrip, drawEinthovenTriangle, swapLabels } from "./heart-renderer.js";
import { drawGlassGlobe, drawSensorComparison, projectGlobePoint } from "./silent-renderer.js";

function makeMockCanvas(width = 200, height = 180) {
  const calls = [];
  const texts = [];
  const ctx = {
    clearRect: (...a) => calls.push(["clearRect", ...a]),
    createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
    putImageData: () => calls.push(["putImageData"]),
    createRadialGradient: () => ({ addColorStop: () => {} }),
    beginPath: () => calls.push(["beginPath"]),
    closePath: () => {},
    moveTo: () => {},
    lineTo: () => {},
    arc: () => calls.push(["arc"]),
    ellipse: () => {},
    roundRect: () => calls.push(["roundRect"]),
    fill: () => calls.push(["fill"]),
    stroke: () => calls.push(["stroke"]),
    fillRect: () => calls.push(["fillRect"]),
    strokeRect: () => calls.push(["strokeRect"]),
    fillText: (text) => texts.push(String(text)),
    save: () => {},
    restore: () => {},
  };
  return { width, height, getContext: () => ctx, calls, texts };
}

describe("divergingColor", () => {
  // EEG palette maps negative to blue, zero to near-white, and positive to red.
  it("maps negative zero and positive values for eeg palette", () => {
    const neg = divergingColor(-1, "eeg");
    const mid = divergingColor(0, "eeg");
    const pos = divergingColor(1, "eeg");
    assert.ok(neg[2] > neg[0]);
    assert.deepEqual(mid, [249, 248, 246]);
    assert.ok(pos[0] > pos[2]);
  });

  // MEG palette maps negative to teal and positive to plum, clamping beyond unit range.
  it("maps meg palette and clamps out-of-range inputs", () => {
    assert.deepEqual(divergingColor(5, "meg"), divergingColor(1, "meg"));
    assert.deepEqual(divergingColor(-5, "meg"), divergingColor(-1, "meg"));
    const neg = divergingColor(-1, "meg");
    const pos = divergingColor(1, "meg");
    assert.equal(neg[0], 0);
    assert.ok(pos[2] > pos[1]);
  });
});

describe("gridMaxAbs", () => {
  // Returns the maximum absolute finite value while ignoring NaN and Infinity.
  it("ignores non-finite entries and returns max absolute finite value", () => {
    assert.equal(gridMaxAbs([NaN, -3.5, 2.0, Infinity, -1.2]), 3.5);
    assert.equal(gridMaxAbs([NaN, NaN]), 0);
    assert.equal(gridMaxAbs([]), 0);
  });
});

describe("bilinearSampleGrid", () => {
  // Returns null outside the unit disk or when all neighboring cells are NaN.
  it("returns null outside the unit disk or on all-NaN cells", () => {
    const grid = new Float64Array([1, 2, 3, 4]);
    assert.equal(bilinearSampleGrid(grid, 2, 1.1, 0), null);
    assert.equal(bilinearSampleGrid(new Float64Array([NaN, NaN, NaN, NaN]), 2, 0, 0), null);
    assert.equal(bilinearSampleGrid(grid, 0, 0, 0), null);
  });

  // Interpolates smoothly at the center of a 2x2 grid and ignores NaN corners.
  it("interpolates center values and skips NaN neighbors", () => {
    const grid = new Float64Array([0, 2, 4, 6]);
    assert.ok(Math.abs(bilinearSampleGrid(grid, 2, 0, 0) - 3) < 1e-9);
    const partial = new Float64Array([10, NaN, NaN, NaN]);
    assert.equal(bilinearSampleGrid(partial, 2, 0, 0), 10);
  });
});

describe("swapLabels", () => {
  // Identifies swapped vertices accurately for all four wiring modes.
  it("marks swapped vertices for each wiring mode", () => {
    assert.deepEqual(swapLabels("none").swapped, []);
    assert.deepEqual(swapLabels("ra-la").swapped, ["ra", "la"]);
    assert.deepEqual(swapLabels("ra-ll").swapped, ["ra", "ll"]);
    assert.deepEqual(swapLabels("la-ll").swapped, ["la", "ll"]);
  });
});

describe("projectGlobePoint", () => {
  // Origin projects to the globe center with zero depth, and front points have positive depth.
  it("projects origin to center and orders depth front to back", () => {
    const origin = projectGlobePoint(0, 0, 0, 135, 143, 100, 0.092);
    assert.equal(origin.px, 135);
    assert.equal(origin.py, 143);
    assert.equal(origin.depth, 0);

    const front = projectGlobePoint(0, 0, 0.092, 135, 143, 100, 0.092);
    const back = projectGlobePoint(0, 0, -0.092, 135, 143, 100, 0.092);
    assert.ok(front.depth > 0);
    assert.ok(back.depth < 0);
  });
});

describe("canvasRenderers", () => {
  // Draws arrow and colorbar primitives onto a 2D canvas context.
  it("draws arrows and colorbar legends without throwing", () => {
    const c = makeMockCanvas(200, 180);
    const ctx = c.getContext("2d");
    drawArrow(ctx, 10, 10, 40, 20, "#111", "#fff");
    drawColorbar(ctx, 100, 150, 80, "eeg", 2.5, "µV", false);
    assert.ok(c.calls.some((x) => x[0] === "stroke"));
    assert.ok(c.texts.includes("+2.5 µV"));
  });

  // Renders EEG and MEG topoplots including zero-field banner and electrode labels.
  it("renders eeg and meg topoplots with electrodes and zero banner", () => {
    const c = makeMockCanvas(80, 70);
    drawTopoplot(c, new Float64Array([1, -1, 0.5, -0.5]), 2, {
      palette: "eeg",
      unit: "µV",
      electrodes: [{ name: "Cz", u: 0, v: 0, uv: 0.5 }],
      dipole: { posX: 0.01, posY: 0.05, posZ: 0.01, momX: 1e-8, momZ: 0 },
    });
    assert.ok(c.calls.some((x) => x[0] === "putImageData"));
    assert.ok(c.texts.includes("Cz"));

    const cMeg = makeMockCanvas(80, 70);
    drawTopoplot(cMeg, new Float64Array([0, 0, 0, 0]), 2, {
      palette: "meg",
      unit: "fT",
      dipole: { posX: 0, posY: 0.05, posZ: 0, momX: 0, momZ: 0 },
      zeroBanner: "MEG BLIND — 0.00 fT",
    });
    assert.ok(cMeg.texts.includes("MEG BLIND — 0.00 fT"));
  });

  // Renders Einthoven triangle and 6-lead ECG strip with all lead names.
  it("renders einthoven triangle and six-lead ecg strip", () => {
    const peak = { leadI: 0.5, leadII: 1.0, leadIII: 0.5, aVR: -0.75, aVL: 0, aVF: 0.75 };
    const tri = makeMockCanvas(240, 200);
    drawEinthovenTriangle(tri, 60, "ra-la", peak);
    assert.ok(tri.texts.some((t) => t.includes("LA*")));

    const strip = makeMockCanvas(260, 200);
    const wave = new Float64Array([0, 0.5, 1.0, 0]);
    drawEcgStrip(strip, { leadI: wave, leadII: wave, leadIII: wave, aVR: wave, aVL: wave, aVF: wave }, peak);
    assert.ok(strip.texts.includes("Lead I"));
    assert.ok(strip.texts.includes("aVF"));
  });

  // Renders glass globe and 32-electrode comparison chart.
  it("renders glass globe and sensor comparison chart", () => {
    const sensors = [{ x: 0.01, y: 0.09, z: 0.01, vTrueUv: 1.2, vCombinedUv: 1.2 }];
    const sources = [{ x: 0.01, y: 0.06, z: 0.01, trueMoment: [10, 0, 0], combinedMoment: [12, 1, 0] }];
    const g = makeMockCanvas(180, 180);
    drawGlassGlobe(g, sensors, sources, "combined", "Arrangement B");
    assert.ok(g.texts.includes("Arrangement B"));

    const cmp = makeMockCanvas(240, 160);
    drawSensorComparison(cmp, sensors);
    assert.ok(cmp.texts.some((t) => t.includes("32 Scalp Electrodes")));
  });
});
