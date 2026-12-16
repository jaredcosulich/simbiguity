import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { ViewportTools } from "./viewport-tools.js";

function fakeCanvas() {
  const listeners = {};
  return {
    clientWidth: 640,
    clientHeight: 480,
    width: 640,
    height: 480,
    setPointerCapture() {},
    addEventListener(type, fn) {
      (listeners[type] ??= []).push(fn);
    },
    fire(type, ev = {}) {
      for (const fn of listeners[type] ?? []) fn(ev);
    },
  };
}

function createRecorder() {
  const entries = [];
  return {
    record(value) {
      entries.push(value);
    },
    entries() {
      return entries.slice();
    },
  };
}

describe("ViewportTools", () => {
  // Orbit mode left-drag orbits camera and wheel zooms without triggering terrain tool actions
  it("orbits on left drag in orbit mode and zooms on wheel", () => {
    const canvas = fakeCanvas();
    const events = createRecorder();
    const tools = new ViewportTools(canvas, {
      getTool: () => "orbit",
      pick: () => ({ xM: 100, zM: 100 }),
      onOrbit: (dy, dp) => events.record(["orbit", Math.sign(dy), Math.sign(dp)]),
      onZoom: (f) => events.record(["zoom", f > 1 ? "out" : "in"]),
      onApply: (t) => events.record(["apply", t]),
    });

    canvas.fire("pointerdown", { button: 0, pointerId: 1, clientX: 10, clientY: 10 });
    assert.deepEqual(tools.orbitDrag, { x: 10, y: 10 });
    canvas.fire("pointermove", { button: 0, pointerId: 1, clientX: 30, clientY: 20 });
    assert.deepEqual(tools.orbitDrag, { x: 30, y: 20 });
    canvas.fire("pointerup", { pointerId: 1 });
    assert.equal(tools.orbitDrag, null);
    canvas.fire("wheel", { deltaY: 100, preventDefault() {} });
    canvas.fire("wheel", { deltaY: -100, preventDefault() {} });

    assert.deepEqual(events.entries(), [
      ["orbit", -1, 1],
      ["zoom", "out"],
      ["zoom", "in"],
    ]);
  });

  // Firebreak tool drags ray-pick terrain segments without orbiting the camera
  it("applies firebreak drag segments without orbiting and ignores ray misses", () => {
    const canvas = fakeCanvas();
    const events = createRecorder();
    let tool = "firebreak";
    const tools = new ViewportTools(canvas, {
      getTool: () => tool,
      pick: (sx, sy) => (sx < 0 ? null : { xM: sx, zM: sy }),
      onOrbit: () => events.record("orbit"),
      onZoom: () => {},
      onApply: (t, w, prev) => events.record([t, w.xM, prev.xM]),
    });

    // Miss on pointerdown does nothing.
    canvas.fire("pointerdown", { button: 0, pointerId: 1, offsetX: -5, offsetY: 10 });
    assert.equal(tools.toolDrag, null);
    // Valid drag emits initial point and segment.
    canvas.fire("pointerdown", { button: 0, pointerId: 1, offsetX: 50, offsetY: 60 });
    assert.deepEqual(tools.toolDrag, { xM: 50, zM: 60 });
    canvas.fire("pointermove", { button: 0, pointerId: 1, offsetX: 90, offsetY: 60 });
    canvas.fire("pointerup", { pointerId: 1 });
    assert.equal(tools.toolDrag, null);
    // After pointerup, move does not paint.
    canvas.fire("pointermove", { button: 0, pointerId: 1, offsetX: 120, offsetY: 60 });

    // Ignite only fires on pointerdown, not drag.
    tool = "ignite";
    canvas.fire("pointerdown", { button: 0, pointerId: 2, offsetX: 40, offsetY: 50 });
    canvas.fire("pointermove", { button: 0, pointerId: 2, offsetX: 80, offsetY: 50 });
    canvas.fire("pointercancel", { pointerId: 2 });

    // Right-click drag still orbits even when firebreak or ignite tool is selected.
    canvas.fire("pointerdown", { button: 2, pointerId: 3, clientX: 0, clientY: 0 });
    canvas.fire("pointermove", { button: 2, pointerId: 3, clientX: 10, clientY: 0 });

    assert.deepEqual(events.entries(), [
      ["firebreak", 50, 50],
      ["firebreak", 90, 50],
      ["ignite", 40, 40],
      "orbit",
    ]);
  });
});
