import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawRootSegments,
  drawSoilAxes,
  drawSoilBadges,
  drawTurfAndCollars,
} from "./soil-overlays.js";
import {
  bindSoilWatering,
  computePlotRect,
  drawSoilPanel,
  moistureToRgb,
  pointerToSoilFrac,
  soilToCanvas,
} from "./soil-panel.js";

function makeFakeContext() {
  const ops = [];
  return {
    ops,
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    lineCap: "butt",
    font: "",
    textAlign: "left",
    textBaseline: "alphabetic",
    imageSmoothingEnabled: false,
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    strokeRect: (...a) => ops.push(["strokeRect", ...a]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    beginPath: () => ops.push(["beginPath"]),
    rect: (...a) => ops.push(["rect", ...a]),
    clip: () => ops.push(["clip"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    arc: (...a) => ops.push(["arc", ...a]),
    roundRect: (...a) => ops.push(["roundRect", ...a]),
    stroke: () => ops.push(["stroke"]),
    fill: () => ops.push(["fill"]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
    fillText: (text, x, y) => ops.push(["fillText", text, x, y]),
    measureText: (text) => ({ width: text.length * 6 }),
    createLinearGradient: () => ({ addColorStop: () => {} }),
    drawImage: (...a) => ops.push(["drawImage", ...a]),
  };
}

describe("moistureToRgb", () => {
  // Maps dry soil to warm tan, moderate loam to brown, and wet soil to deep damp blue-slate.
  it("maps dry moderate and wet volumetric moisture into distinct rgb triples", () => {
    const dry = moistureToRgb(0.10);
    const mid = moistureToRgb(0.246);
    const wet = moistureToRgb(0.45);
    assert.deepEqual(dry, [202, 166, 122]);
    assert.deepEqual(wet, [44, 84, 118]);
    assert.ok(dry[0] > mid[0] && mid[0] > wet[0]);
    assert.ok(wet[2] > mid[2]);
  });
});

describe("soilToCanvas and computePlotRect", () => {
  // Maps soil metric coordinates linearly into the computed plot rectangle and clamps depth.
  it("projects soil coordinates into canvas plot pixels and clamps depth bounds", () => {
    const plot = computePlotRect(680, 240);
    assert.equal(plot.x, 46);
    assert.equal(plot.y, 24);
    assert.equal(plot.w, 620);
    assert.equal(plot.h, 192);

    const [cx, cy] = soilToCanvas(0, 0, plot);
    assert.equal(cx, plot.x + plot.w * 0.5);
    assert.equal(cy, plot.y);

    const [bx, by] = soilToCanvas(1.2, -1.5, plot);
    assert.equal(bx, plot.x + plot.w);
    assert.equal(by, plot.y + plot.h);

    const [, clampedTop] = soilToCanvas(0, 0.5, plot);
    assert.equal(clampedTop, plot.y);
  });
});

describe("pointerToSoilFrac", () => {
  // Converts pointer coordinates inside the plot to normalized fractions and returns null outside or on empty rect.
  it("returns normalized fractions inside the plot and null outside", () => {
    const canvas = {
      width: 680,
      height: 240,
      getBoundingClientRect: () => ({ left: 10, top: 20, width: 680, height: 240 }),
    };
    const center = pointerToSoilFrac(canvas, 10 + 46 + 310, 20 + 24 + 96);
    assert.ok(center);
    assert.ok(Math.abs(center.xFrac - 0.5) < 1e-9);
    assert.ok(Math.abs(center.depthFrac - 0.5) < 1e-9);

    assert.equal(pointerToSoilFrac(canvas, 12, 24), null);
    const empty = {
      width: 680,
      height: 240,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 0, height: 0 }),
    };
    assert.equal(pointerToSoilFrac(empty, 100, 100), null);
  });
});

function makePourRecorder() {
  const pours = [];
  return {
    push: (x, d, amt) => pours.push({ x, d, amt }),
    list: () => pours.slice(),
  };
}

describe("bindSoilWatering", () => {
  // Dispatches watering callbacks on pointer down and drag move inside the soil plot until pointer up.
  it("pours water on pointerdown and pointermove and stops on pointerup", () => {
    const listeners = new Map();
    const rec = makePourRecorder();
    const canvas = {
      width: 680,
      height: 240,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 680, height: 240 }),
      setPointerCapture: () => {},
      addEventListener: (ev, fn) => listeners.set(ev, fn),
    };
    bindSoilWatering(null, () => {});
    bindSoilWatering(canvas, (x, d, amt) => rec.push(x, d, amt));

    listeners.get("pointermove")({ clientX: 356, clientY: 120 });
    assert.equal(rec.list().length, 0);

    listeners.get("pointerdown")({ pointerId: 1, clientX: 356, clientY: 120 });
    listeners.get("pointermove")({ clientX: 400, clientY: 140 });
    listeners.get("pointerup")({});
    listeners.get("pointermove")({ clientX: 420, clientY: 150 });
    const recorded = rec.list();
    assert.equal(recorded.length, 2);
    assert.ok(recorded[0].x > 0.45 && recorded[0].x < 0.55);
    assert.ok(recorded[1].x > recorded[0].x);
    assert.equal(recorded[0].amt, 1.1);
  });
});

describe("soil overlays and drawSoilPanel", () => {
  // Renders turf collars, axes, root segments, and wilted/turgid/competing badges onto a 2D context.
  it("paints turf collars axes root segments and badges cleanly", () => {
    const ctx = makeFakeContext();
    const plot = computePlotRect(680, 240);
    const segs = new Float32Array([
      0, 0, 0, -0.3, 0.005, 0.004, 0, 2,
      -0.34, 0, -0.25, -0.2, 0.004, 0.003, 1, 3,
    ]);

    drawTurfAndCollars(ctx, plot, { wiltingFraction: 0.9, competingPlants: 2 }, soilToCanvas);
    drawSoilAxes(ctx, plot, soilToCanvas);
    drawRootSegments(ctx, plot, segs, soilToCanvas);
    drawRootSegments(ctx, plot, new Float32Array(0), soilToCanvas);
    drawSoilBadges(ctx, plot, {
      uptakeFraction: 0,
      soilPotentialMpa: -1.8,
      rootCentroidShiftCm: 12.4,
      taprootLengthM: 0.30,
      competingPlants: 1,
    });
    drawSoilBadges(ctx, plot, {
      uptakeFraction: 0.5,
      soilPotentialMpa: -0.6,
      rootCentroidShiftCm: -8.0,
      rootDays: 70,
      competingPlants: 2,
    });
    drawSoilBadges(ctx, plot, null);

    const texts = ctx.ops.filter(([k]) => k === "fillText").map(([, t]) => t);
    assert.ok(texts.some((t) => t.includes("Wilted")));
    assert.ok(texts.some((t) => t.includes("toward water")));
    assert.ok(texts.some((t) => t.includes("2 competing roots")));
    assert.ok(ctx.ops.some(([k]) => k === "arc"));

    // drawSoilPanel handles missing canvas/context and renders full panel without heatmap in Node.
    drawSoilPanel(null, null, null, null);
    const panelCtx = makeFakeContext();
    const fakeCanvas = {
      width: 0,
      height: 0,
      clientWidth: 680,
      clientHeight: 240,
      getContext: () => panelCtx,
    };
    drawSoilPanel(fakeCanvas, { nx: 0, ny: 0, moisture: new Float32Array(0) }, segs, {
      uptakeFraction: 1,
      soilPotentialMpa: -0.02,
      rootCentroidShiftCm: 0.5,
      taprootLengthM: 0.30,
      competingPlants: 1,
    });
    assert.equal(fakeCanvas.width, 680);
    assert.ok(panelCtx.ops.some(([k]) => k === "strokeRect"));
  });
});
