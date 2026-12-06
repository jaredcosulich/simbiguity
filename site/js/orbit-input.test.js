import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEGREES_PER_PIXEL, ZOOM_STEP, bindOrbitZoom, orbitDelta, zoomFactor } from "./orbit-input.js";

describe("orbitDelta", () => {
  // 10 px right is 4° of yaw the other way; 5 px down is 2° of pitch.
  it("turns pixels into degrees", () => {
    assert.deepEqual(orbitDelta(10, 5), [-4, 2]);
    assert.deepEqual(orbitDelta(0, 0), [-0, 0]);
    assert.equal(DEGREES_PER_PIXEL, 0.4);
  });
});

describe("zoomFactor", () => {
  // Scrolling away (positive deltaY) moves out by 10%; towards you, back in.
  it("zooms out on positive deltaY and in otherwise", () => {
    assert.equal(zoomFactor(100), ZOOM_STEP);
    assert.equal(zoomFactor(-3), 1 / ZOOM_STEP);
    assert.equal(zoomFactor(100) * zoomFactor(-100), 1);
  });
});

/** A fake canvas that keeps its listeners so a test can fire events. */
function fakeCanvas() {
  const on = {};
  return {
    on,
    addEventListener: (type, fn) => { on[type] = fn; },
    setPointerCapture: () => {},
  };
}

describe("bindOrbitZoom", () => {
  // Only a drag orbits: moving without a button down does nothing, a drag
  // orbits by the distance since the last move, and letting go stops it.
  // Each orbit redraws.
  it("orbits while dragging", () => {
    const canvas = fakeCanvas();
    const orbits = [];
    let draws = 0;
    bindOrbitZoom(canvas, () => ({ orbit: (y, p) => orbits.push([y, p]), zoom: () => {} }), () => { draws += 1; });
    canvas.on.pointermove({ clientX: 50, clientY: 50 });
    canvas.on.pointerdown({ clientX: 0, clientY: 0, pointerId: 1 });
    canvas.on.pointermove({ clientX: 10, clientY: 5 });
    canvas.on.pointermove({ clientX: 20, clientY: 5 });
    canvas.on.pointerup({});
    canvas.on.pointermove({ clientX: 90, clientY: 90 });
    assert.deepEqual(orbits, [[-4, 2], [-4, 0]]);
    assert.equal(draws, 2);
  });

  // The wheel zooms the view that is current at the time, not the one that
  // existed when the listeners were wired, and stops the page scrolling.
  it("zooms the current view and keeps the page still", () => {
    const canvas = fakeCanvas();
    const zooms = [];
    let view = { orbit: () => {}, zoom: (f) => zooms.push(["old", f]) };
    bindOrbitZoom(canvas, () => view, () => {});
    view = { orbit: () => {}, zoom: (f) => zooms.push(["new", f]) };
    let prevented = false;
    canvas.on.wheel({ deltaY: 1, preventDefault: () => { prevented = true; } });
    assert.deepEqual(zooms, [["new", ZOOM_STEP]]);
    assert.ok(prevented);
  });
});
