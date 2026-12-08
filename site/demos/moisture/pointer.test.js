import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindCanvasPointer,
  canvasPixelCoords,
  isDragMotion,
  ORBIT_SENSITIVITY,
  wheelZoomFactor,
} from "./pointer.js";

describe("isDragMotion", () => {
  // Tiny pointer jitters within four CSS pixels count as clicks, not drags.
  it("treats movements up to 4 pixels as clicks", () => {
    assert.equal(isDragMotion(0, 0), false);
    assert.equal(isDragMotion(3, 2), false);
    assert.equal(isDragMotion(4, 0), false);
  });

  // Larger pointer motion switches into camera orbit mode.
  it("treats movements beyond 4 pixels as drags", () => {
    assert.equal(isDragMotion(5, 0), true);
    assert.equal(isDragMotion(3, 4), true);
  });
});

describe("canvasPixelCoords", () => {
  // Subtracts the canvas top-left origin and scales by devicePixelRatio.
  it("maps client coordinates into scaled backing pixels", () => {
    assert.deepEqual(canvasPixelCoords(150, 80, { left: 100, top: 30 }, 2), [100, 100]);
  });

  // Invalid or zero devicePixelRatio falls back safely to 1.
  it("falls back to scale 1 on non positive dpr", () => {
    assert.deepEqual(canvasPixelCoords(120, 60, { left: 20, top: 10 }, 0), [100, 50]);
    assert.deepEqual(canvasPixelCoords(120, 60, { left: 20, top: 10 }, Number.NaN), [100, 50]);
  });
});

describe("wheelZoomFactor", () => {
  // Scrolling down zooms out and scrolling up zooms in.
  it("zooms out on positive deltaY and in on negative deltaY", () => {
    assert.equal(wheelZoomFactor(120), 1.08);
    assert.equal(wheelZoomFactor(-120), 0.92);
  });
});

describe("bindCanvasPointer", () => {
  // A short click triggers onDripAt, a drag triggers onOrbit, and wheel triggers onZoom.
  it("dispatches click to drip drag to orbit and wheel to zoom", () => {
    const handlersMap = {};
    const canvas = {
      captured: [],
      setPointerCapture(id) { this.captured.push(id); },
      getBoundingClientRect: () => ({ left: 10, top: 20 }),
      addEventListener(type, fn) { handlersMap[type] = fn; },
    };
    const events = [];
    bindCanvasPointer(
      canvas,
      {
        onOrbit: (dy, dp) => events.push(["orbit", dy, dp]),
        onDripAt: (px, py) => events.push(["drip", px, py]),
        onZoom: (f) => events.push(["zoom", f]),
      },
      () => 2,
    );

    // Short click -> drip at scaled pixel coords
    handlersMap.pointerdown({ pointerId: 1, clientX: 60, clientY: 70 });
    handlersMap.pointermove({ clientX: 61, clientY: 71 });
    handlersMap.pointerup({ clientX: 61, clientY: 71 });

    // Drag -> orbit, no drip on release
    handlersMap.pointerdown({ pointerId: 2, clientX: 100, clientY: 100 });
    handlersMap.pointermove({ clientX: 110, clientY: 120 });
    handlersMap.pointerup({ clientX: 110, clientY: 120 });

    // Wheel -> zoom with preventDefault
    let prevented = false;
    handlersMap.wheel({ deltaY: 100, preventDefault: () => { prevented = true; } });

    assert.deepEqual(canvas.captured, [1, 2]);
    assert.equal(prevented, true);
    assert.deepEqual(events, [
      ["drip", 102, 102],
      ["orbit", -10 * ORBIT_SENSITIVITY, 20 * ORBIT_SENSITIVITY],
      ["zoom", 1.08],
    ]);
  });
});
