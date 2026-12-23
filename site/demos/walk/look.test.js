import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindLook, LOOK_DEG_PER_PX, lookDelta } from "./look.js";

describe("lookDelta", () => {
  // Moving the mouse right turns right (negative yaw) and moving it down
  // looks down (negative pitch), 0.2 degrees per pixel.
  it("turns the way the mouse moves", () => {
    assert.deepEqual(lookDelta(10, -5), [-10 * LOOK_DEG_PER_PX, 5 * LOOK_DEG_PER_PX]);
    assert.deepEqual(lookDelta(10, 0), [-2, -0]);
  });
});

/** A fake element that records its listeners. */
function target() {
  const t = { on: {}, addEventListener: (type, f) => { t.on[type] = f; } };
  return t;
}

describe("bindLook", () => {
  // Without pointer lock, dragging turns by how far the mouse moved since
  // the last move; letting go stops it.
  it("turns while dragging", () => {
    const canvas = { ...target(), focus() { this.focused = true; } };
    const win = target();
    const looks = [];
    bindLook(canvas, (y, p) => looks.push([y, p]), { doc: { pointerLockElement: null }, win });
    canvas.on.pointermove({ clientX: 5, clientY: 5 });
    canvas.on.pointerdown({ clientX: 0, clientY: 0 });
    canvas.on.pointermove({ clientX: 10, clientY: 0 });
    win.on.pointerup();
    canvas.on.pointermove({ clientX: 50, clientY: 0 });
    assert.deepEqual(looks, [[-2, -0]]);
    assert.ok(canvas.focused);
  });

  // With the pointer locked to the view, every mouse move turns.
  it("turns on every move when locked", () => {
    const canvas = target();
    const looks = [];
    bindLook(canvas, (y, p) => looks.push([y, p]), { doc: { pointerLockElement: canvas }, win: target() });
    canvas.on.pointermove({ movementX: 0, movementY: 10 });
    assert.deepEqual(looks, [[-0, -2]]);
  });

  // Forwards pointerdown and active pointermove events to onInput for latency tracking.
  it("forwards pointerdown and active drag or locked pointermove to onInput", () => {
    const canvas = { ...target(), focus() {} };
    const win = target();
    let seen = [];
    bindLook(canvas, () => {}, {
      doc: { pointerLockElement: null },
      win,
      onInput: (e) => {
        seen = seen.concat([e.type]);
      },
    });
    canvas.on.pointermove({ type: "pointermove", clientX: 5, clientY: 5 });
    canvas.on.pointerdown({ type: "pointerdown", clientX: 0, clientY: 0 });
    canvas.on.pointermove({ type: "pointermove", clientX: 8, clientY: 0 });
    win.on.pointerup();
    canvas.on.pointermove({ type: "pointermove", clientX: 20, clientY: 0 });
    assert.deepEqual(seen, ["pointerdown", "pointermove"]);
  });
});
