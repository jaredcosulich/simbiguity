import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindNakayaDrag,
  drawNakayaDiagram,
  nakayaToPixel,
  pixelToNakaya,
} from "./nakaya-diagram.js";

function makeMockCanvas(width = 420, height = 290) {
  const ops = [];
  const listeners = new Map();
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    textBaseline: "",
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    strokeRect: (...a) => ops.push(["strokeRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    closePath: () => ops.push(["closePath"]),
    arc: (...a) => ops.push(["arc", ...a]),
    fill: () => ops.push(["fill"]),
    stroke: () => ops.push(["stroke"]),
    fillText: (...a) => ops.push(["fillText", ...a]),
    setLineDash: (...a) => ops.push(["setLineDash", ...a]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    translate: (...a) => ops.push(["translate", ...a]),
    rotate: (...a) => ops.push(["rotate", ...a]),
  };
  return {
    width,
    height,
    ops,
    getContext: () => ctx,
    getBoundingClientRect: () => ({ left: 0, top: 0, width, height }),
    setPointerCapture: () => {},
    addEventListener: (type, fn) => listeners.set(type, fn),
    emit: (type, event) => listeners.get(type)?.(event),
  };
}

describe("nakayaToPixel", () => {
  // Maps warm 0 C left, cold -30 C right, and clamps out-of-range coordinates.
  it("maps temperature and supersaturation into plot coordinates with clamping", () => {
    const [xWarm, yLow] = nakayaToPixel(0, 0.02, 420, 290);
    const [xCold, yHigh] = nakayaToPixel(-30, 0.34, 420, 290);
    assert.ok(xWarm < xCold);
    assert.ok(yHigh < yLow);
    assert.deepEqual(nakayaToPixel(20, -1, 420, 290), [xWarm, yLow]);
    assert.deepEqual(nakayaToPixel(-90, 2.0, 420, 290), [xCold, yHigh]);
  });
});

describe("pixelToNakaya", () => {
  // Round-trips interior diagram points back to temperature and supersaturation.
  it("round-trips interior Nakaya diagram coordinates accurately", () => {
    const [px, py] = nakayaToPixel(-15, 0.24, 420, 290);
    const pt = pixelToNakaya(px, py, 420, 290);
    assert.equal(pt.tempC, -15);
    assert.equal(pt.supersat, 0.24);
  });
});

describe("drawNakayaDiagram", () => {
  // Draws regime bands, saturation curve, axes, and multi-layer waypoint arrows.
  it("draws morphology bands axes and multi-layer fall path", () => {
    const canvas = makeMockCanvas();
    drawNakayaDiagram(canvas, [
      { tempC: -2, supersat: 0.12, steps: 14 },
      { tempC: -15, supersat: 0.25, steps: 220 },
    ]);
    assert.ok(canvas.ops.some((op) => op[0] === "fillText" && op[1] === "Dendrites"));
    assert.ok(canvas.ops.some((op) => op[0] === "fillText" && op[1] === "Plates"));
    assert.equal(canvas.ops.filter((op) => op[0] === "arc").length, 2);
  });

  // Returns safely without throwing when 2D context is unavailable.
  it("handles a missing 2D context cleanly", () => {
    let called = 0;
    assert.doesNotThrow(() =>
      drawNakayaDiagram(
        {
          width: 100,
          height: 100,
          getContext: () => {
            called += 1;
            return null;
          },
        },
        [],
      ),
    );
    assert.equal(called, 1);
  });
});

describe("bindNakayaDrag", () => {
  // Dragging an existing waypoint updates its conditions; dragging empty space builds a two-layer path.
  it("updates waypoints and builds custom two-layer paths via pointer drag", () => {
    const canvas = makeMockCanvas();
    let layers = [{ tempC: -2, supersat: 0.12, steps: 24 }];
    let customCount = 0;

    bindNakayaDrag(
      canvas,
      () => layers,
      (next) => { layers = next; },
      () => { customCount += 1; },
    );

    // Drag waypoint 0 from -2 C to -15 C, 0.24.
    const [wx, wy] = nakayaToPixel(-2, 0.12, 420, 290);
    const [tx, ty] = nakayaToPixel(-15, 0.24, 420, 290);
    canvas.emit("pointerdown", { pointerId: 1, clientX: wx, clientY: wy });
    canvas.emit("pointermove", { pointerId: 1, clientX: tx, clientY: ty });
    canvas.emit("pointerup", { pointerId: 1 });
    assert.equal(layers.length, 1);
    assert.equal(layers[0].tempC, -15);
    assert.equal(layers[0].supersat, 0.24);

    // Click and drag in empty space to create a two-layer path.
    const [ax, ay] = nakayaToPixel(-3, 0.10, 420, 290);
    const [bx, by] = nakayaToPixel(-18, 0.28, 420, 290);
    canvas.emit("pointerdown", { pointerId: 2, clientX: ax, clientY: ay });
    canvas.emit("pointermove", { pointerId: 2, clientX: bx, clientY: by });
    canvas.emit("pointerup", { pointerId: 2 });
    assert.equal(layers.length, 2);
    assert.equal(customCount, 1);
  });
});
