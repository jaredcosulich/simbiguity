import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  COLORS,
  MARGINAL_RAY_KIND,
  blitRgba,
  drawArrowHead,
  drawDiagram,
  objectDistanceFromEyeDrag,
  objectDistanceFromPointer,
} from "./diagram.js";
import { OBJECT_MAX_M, OBJECT_MIN_M } from "./state.js";

function makeFakeContext() {
  const ops = [];
  return {
    ops,
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    save() { ops.push(["save"]); },
    restore() { ops.push(["restore"]); },
    fillRect(x, y, w, h) { ops.push(["fillRect", x, y, w, h]); },
    setLineDash(d) { ops.push(["setLineDash", d]); },
    beginPath() { ops.push(["beginPath"]); },
    moveTo(x, y) { ops.push(["moveTo", x, y]); },
    lineTo(x, y) { ops.push(["lineTo", x, y]); },
    closePath() { ops.push(["closePath"]); },
    stroke() { ops.push(["stroke"]); },
    fill() { ops.push(["fill"]); },
    arc(x, y, r) { ops.push(["arc", x, y, r]); },
    fillText(text, x, y) { ops.push(["fillText", text, x, y]); },
    putImageData(img, x, y) { ops.push(["putImageData", img.width, img.height, x, y]); },
  };
}

describe("objectDistanceFromPointer", () => {
  // Maps pointer x coordinates linearly to clamped object distances in metres.
  it("maps pointer x to clamped object distance", () => {
    const rect = { left: 100, width: 400 };
    const bounds = { xMin: -0.2, xMax: 0.2 };
    assert.equal(objectDistanceFromPointer(200, rect, bounds), 0.1);
    assert.equal(objectDistanceFromPointer(0, rect, bounds), OBJECT_MAX_M);
    assert.equal(objectDistanceFromPointer(500, rect, bounds), OBJECT_MIN_M);
  });
});

describe("objectDistanceFromEyeDrag", () => {
  // Dragging upward raises the glass farther from the text and increases object distance.
  it("increases object distance when dragging upward and decreases when dragging downward", () => {
    assert.equal(objectDistanceFromEyeDrag(0.04, -36), 0.05);
    assert.equal(objectDistanceFromEyeDrag(0.04, 36), 0.03);
    assert.equal(objectDistanceFromEyeDrag(0.04, 0), 0.04);
  });

  // Clamps extreme vertical drags to the valid object distance range.
  it("clamps extreme upward and downward drags to object bounds", () => {
    assert.equal(objectDistanceFromEyeDrag(0.04, -5000), OBJECT_MAX_M);
    assert.equal(objectDistanceFromEyeDrag(0.04, 5000), OBJECT_MIN_M);
  });

  // Respects custom pxPerCm scaling and guards non-positive pxPerCm values.
  it("supports custom pxPerCm sensitivity and guards non-positive values", () => {
    assert.equal(objectDistanceFromEyeDrag(0.04, -20, 20), 0.05);
    assert.equal(objectDistanceFromEyeDrag(0.04, -1, 0), 0.05);
  });
});

describe("drawArrowHead", () => {
  // Draws a closed three-vertex triangle and fills it on the canvas context.
  it("draws a filled triangular arrowhead", () => {
    const ctx = makeFakeContext();
    drawArrowHead(ctx, 0, 0, 10, 0, 8);
    assert.equal(ctx.ops.filter(([k]) => k === "lineTo").length, 2);
    assert.ok(ctx.ops.some(([k]) => k === "closePath"));
    assert.ok(ctx.ops.some(([k]) => k === "fill"));
  });
});

describe("drawDiagram", () => {
  // Strokes solid, dashed, and arrowed segments and renders all marker labels.
  it("strokes segments and renders markers for every optical bench", () => {
    const ctx = makeFakeContext();
    const canvas = { clientWidth: 400, clientHeight: 220, width: 0, height: 0, getContext: () => ctx };
    drawDiagram(
      canvas,
      {
        bench: "magnifier",
        bounds: { xMin: -0.25, xMax: 0.25, yMin: -0.1, yMax: 0.1 },
        segments: [
          { x1: -0.2, y1: 0, x2: 0.2, y2: 0, kind: 0, style: 0 },
          { x1: -0.04, y1: 0, x2: -0.04, y2: 0.02, kind: 2, style: 2 },
          { x1: 0, y1: 0.02, x2: -0.2, y2: 0.08, kind: 8, style: 1 },
        ],
        markers: [
          { x: -0.05, y: 0, kind: 0, value: 0.05 },
          { x: 0.05, y: 0, kind: 1, value: 0.05 },
          { x: 0, y: 0, kind: 2, value: 0 },
          { x: -0.04, y: 0.02, kind: 3, value: 0.04 },
          { x: -0.2, y: 0.08, kind: 4, value: 0 },
          { x: 0.1, y: 0, kind: 5, value: 0 },
          { x: 0.1, y: 0, kind: 6, value: 1 },
          { x: 0.1, y: 0, kind: 7, value: 0.1 },
        ],
      },
      { dpr: 2, dark: true },
    );
    assert.equal(canvas.width, 800);
    assert.equal(canvas.height, 440);
    const labels = ctx.ops.filter(([k]) => k === "fillText").map(([, t]) => t);
    assert.ok(labels.includes("F"));
    assert.ok(labels.includes("F′"));
    assert.ok(labels.includes("Lens"));
    assert.ok(labels.includes("Object"));
    assert.ok(labels.includes("Virtual image"));
    assert.ok(labels.includes("Sharp focus"));
    assert.ok(labels.includes("Table smear"));
    assert.ok(ctx.ops.some(([k]) => k === "setLineDash"));
  });

  // Draws five marginal Snell rays and the marginal focus marker only when the edge-rays toggle is on.
  it("draws five marginal rays and marginal marker when edge rays toggle is enabled", () => {
    const heights = [-0.01, -0.005, 0, 0.005, 0.01];
    const marginalSegments = heights.map((y) => ({
      x1: -0.03,
      y1: y,
      x2: 0.1,
      y2: 0,
      kind: MARGINAL_RAY_KIND,
      style: 0,
    }));
    const result = {
      bench: "magnifier",
      edgeRays: true,
      bounds: { xMin: -0.03, xMax: 0.125, yMin: -0.016, yMax: 0.016 },
      segments: [
        { x1: -0.03, y1: 0, x2: 0.125, y2: 0, kind: 0, style: 0 },
        ...marginalSegments,
      ],
      markers: [
        { x: 0.105, y: 0, kind: 1, value: 0.1 },
        { x: 0.1004, y: 0, kind: 8, value: 45.0 },
      ],
    };

    const ctxOn = makeFakeContext();
    const canvasOn = { clientWidth: 400, clientHeight: 220, width: 0, height: 0, getContext: () => ctxOn };
    drawDiagram(canvasOn, result, { edgeRays: true });
    assert.equal(ctxOn.ops.filter(([k]) => k === "stroke").length, 6);
    const labelsOn = ctxOn.ops.filter(([k]) => k === "fillText").map(([, t]) => t);
    assert.ok(labelsOn.includes("Marginal"));

    const ctxOff = makeFakeContext();
    const canvasOff = { clientWidth: 400, clientHeight: 220, width: 0, height: 0, getContext: () => ctxOff };
    drawDiagram(canvasOff, result, { edgeRays: false });
    assert.equal(ctxOff.ops.filter(([k]) => k === "stroke").length, 1);
    const labelsOff = ctxOff.ops.filter(([k]) => k === "fillText").map(([, t]) => t);
    assert.ok(!labelsOff.includes("Marginal"));
  });

  // Draws raindrop RGB ray kinds and primary or secondary rainbow angle labels.
  it("draws raindrop RGB segments and primary or secondary rainbow labels", () => {
    for (const [k, angle, expected] of [[1, 41.79, "Primary 41.8°"], [2, 51.41, "Secondary 51.4°"]]) {
      const ctx = makeFakeContext();
      const canvas = { clientWidth: 400, clientHeight: 220, width: 0, height: 0, getContext: () => ctx };
      drawDiagram(canvas, {
        bench: "raindrop",
        internalReflections: k,
        bounds: { xMin: -2.45, xMax: 1.45, yMin: -1.45, yMax: 1.45 },
        segments: [
          { x1: -2.3, y1: 0.86, x2: -0.51, y2: 0.86, kind: 14, style: 0 },
          { x1: -0.51, y1: 0.86, x2: 0.8, y2: 0.6, kind: 11, style: 0 },
          { x1: -0.51, y1: 0.86, x2: 0.8, y2: 0.58, kind: 12, style: 2 },
          { x1: -0.51, y1: 0.86, x2: 0.8, y2: 0.56, kind: 13, style: 0 },
        ],
        markers: [
          { x: 0, y: 0, kind: 2, value: k },
          { x: -1.65, y: k === 1 ? -1.18 : 1.18, kind: 9, value: angle },
        ],
      });
      const labels = ctx.ops.filter(([op]) => op === "fillText").map(([, t]) => t);
      assert.ok(labels.includes("Raindrop"));
      assert.ok(labels.includes(expected));
      assert.equal(ctx.ops.filter(([op]) => op === "stroke").length, 4);
    }
  });

  // Draws the magnifier focus-zone bar segment kind 15 and Focus zone label marker kind 10.
  it("draws magnifier focus-zone segment kind 15 and marker kind 10 label", () => {
    const strokes = [];
    const ctx = makeFakeContext();
    ctx.globalAlpha = 1;
    ctx.lineCap = "butt";
    const origStroke = ctx.stroke.bind(ctx);
    ctx.stroke = () => {
      strokes.push({
        strokeStyle: ctx.strokeStyle,
        globalAlpha: ctx.globalAlpha,
        lineWidth: ctx.lineWidth,
        lineCap: ctx.lineCap,
      });
      origStroke();
    };
    const canvas = { clientWidth: 400, clientHeight: 220, width: 0, height: 0, getContext: () => ctx };
    drawDiagram(canvas, {
      bench: "magnifier",
      edgeRays: false,
      bounds: { xMin: -0.25, xMax: 0.15, yMin: -0.1, yMax: 0.1 },
      segments: [
        { x1: -0.05, y1: 0, x2: -0.0417, y2: 0, kind: 15, style: 0 },
      ],
      markers: [
        { x: -0.0458, y: 0, kind: 10, value: 0.0417 },
      ],
    });
    assert.equal(strokes.length, 1);
    assert.equal(strokes[0].strokeStyle, COLORS[15]);
    assert.equal(strokes[0].globalAlpha, 0.35);
    assert.equal(strokes[0].lineWidth, 8);
    assert.equal(strokes[0].lineCap, "round");
    const labels = ctx.ops.filter(([op]) => op === "fillText").map(([, t]) => t);
    assert.ok(labels.includes("Focus zone"));
  });

  // Labels the anamorphic mirror marker as Cylinder or Cone depending on active mirror mode.
  it("labels anamorphic mirror marker for cylinder and cone modes", () => {
    for (const [mirror, expected] of [["cylinder", "Cylinder"], ["cone", "Cone"]]) {
      const ctx = makeFakeContext();
      const canvas = { clientWidth: 400, clientHeight: 220, width: 0, height: 0, getContext: () => ctx };
      drawDiagram(canvas, {
        bench: "anamorphic",
        anamorphicMirror: mirror,
        bounds: { xMin: -0.3, xMax: 0.3, yMin: -0.02, yMax: 0.5 },
        segments: [{ x1: -0.3, y1: 0, x2: 0.3, y2: 0, kind: 0, style: 0 }],
        markers: [
          { x: 0, y: 0, kind: 2, value: 0.04 },
          { x: 0, y: 0.44, kind: 5, value: 0.44 },
          { x: 0.12, y: 0, kind: 7, value: 0.1 },
        ],
      });
      const labels = ctx.ops.filter(([op]) => op === "fillText").map(([, t]) => t);
      assert.ok(labels.includes(expected));
      assert.ok(labels.includes("Eye"));
      assert.ok(labels.includes("Table smear"));
    }
  });
});

describe("blitRgba", () => {
  // Resizes the target canvas and puts an ImageData copy of the RGBA buffer.
  it("resizes canvas and blits RGBA buffer via ImageData", () => {
    const prevImageData = globalThis.ImageData;
    globalThis.ImageData = class FakeImageData {
      constructor(data, width, height) {
        this.data = data;
        this.width = width;
        this.height = height;
      }
    };
    try {
      const ctx = makeFakeContext();
      const canvas = { width: 0, height: 0, getContext: () => ctx };
      const buf = new Uint8ClampedArray(2 * 3 * 4).fill(128);
      blitRgba(canvas, buf, 2, 3);
      assert.equal(canvas.width, 2);
      assert.equal(canvas.height, 3);
      assert.deepEqual(ctx.ops[0], ["putImageData", 2, 3, 0, 0]);
    } finally {
      globalThis.ImageData = prevImageData;
    }
  });
});
