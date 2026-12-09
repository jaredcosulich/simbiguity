import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindCanvasPointer,
  canvasPixelCoords,
  DRAG_THRESHOLD_PX,
  isDragMotion,
  ORBIT_SENSITIVITY,
  wheelZoomFactor,
} from "./pointer.js";

describe("isDragMotion", () => {
  // Small jitter within the Manhattan threshold stays a click rather than a drag.
  it("keeps sub threshold motion as a click", () => {
    assert.equal(isDragMotion(0, 0), false);
    assert.equal(isDragMotion(1, 2), false);
    assert.equal(isDragMotion(DRAG_THRESHOLD_PX, 0), false);
  });

  // Motion beyond the threshold registers as a drag in any direction.
  it("detects drag motion exceeding threshold", () => {
    assert.equal(isDragMotion(4, 0), true);
    assert.equal(isDragMotion(-2, 2), true);
  });
});

describe("canvasPixelCoords", () => {
  // Client coordinates map into DPR-scaled backing-store pixels relative to the canvas rect.
  it("maps client position into dpr scaled canvas pixels", () => {
    assert.deepEqual(canvasPixelCoords(150, 70, { left: 50, top: 20 }, 2), [200, 100]);
  });

  // Non-positive or non-finite DPR falls back safely to 1.
  it("falls back to unity dpr for invalid values", () => {
    assert.deepEqual(canvasPixelCoords(40, 30, { left: 10, top: 5 }, 0), [30, 25]);
    assert.deepEqual(canvasPixelCoords(40, 30, { left: 10, top: 5 }, Number.NaN), [30, 25]);
  });
});

describe("wheelZoomFactor", () => {
  // Positive wheel delta zooms out and negative or zero delta zooms in.
  it("zooms out on positive delta and in on negative delta", () => {
    assert.equal(wheelZoomFactor(120), 1.1);
    assert.equal(wheelZoomFactor(-120), 0.91);
  });
});

describe("bindCanvasPointer", () => {
  // Short click without drag steers the predator; dragging in orbit mode orbits the camera; wheel zooms.
  it("distinguishes click to steer drag to orbit steer mode drag and wheel zoom", () => {
    const listeners = new Map();
    const canvas = {
      addEventListener: (ev, fn) => listeners.set(ev, fn),
      setPointerCapture: () => {},
      getBoundingClientRect: () => ({ left: 10, top: 20 }),
    };

    let steerMode = false;
    const log = [];
    bindCanvasPointer(
      canvas,
      {
        isSteerMode: () => steerMode,
        onOrbit: (dy, dp) => log.push(["orbit", dy, dp]),
        onSteerAt: (px, py) => log.push(["steer", px, py]),
        onZoom: (f) => log.push(["zoom", f]),
      },
      () => 2,
    );

    // 1. Short click in orbit mode -> steers predator at click coordinates.
    listeners.get("pointerdown")({ clientX: 60, clientY: 70, pointerId: 1 });
    listeners.get("pointerup")({ clientX: 60, clientY: 70 });

    // 2. Drag in orbit mode -> orbits camera, does not trigger click-steer on release.
    listeners.get("pointerdown")({ clientX: 100, clientY: 100, pointerId: 2 });
    listeners.get("pointermove")({ clientX: 110, clientY: 95 });
    listeners.get("pointerup")({ clientX: 110, clientY: 95 });

    // 3. Steer mode pointerdown + drag -> steers continuously.
    steerMode = true;
    listeners.get("pointerdown")({ clientX: 30, clientY: 40, pointerId: 3 });
    listeners.get("pointermove")({ clientX: 40, clientY: 50 });
    listeners.get("pointerup")({ clientX: 40, clientY: 50 });

    // 4. Wheel -> prevents default and zooms.
    let prevented = false;
    listeners.get("wheel")({ deltaY: 100, preventDefault: () => { prevented = true; } });

    assert.equal(prevented, true);
    assert.deepEqual(log, [
      ["steer", 100, 100],
      ["orbit", -10 * ORBIT_SENSITIVITY, -5 * ORBIT_SENSITIVITY],
      ["steer", 40, 40],
      ["steer", 60, 60],
      ["zoom", 1.1],
    ]);
  });
});
