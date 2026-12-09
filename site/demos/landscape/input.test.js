import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  LOOK_RAD_PER_PX,
  WALK_KEYS,
  bindDragLook,
  bindWalkKeys,
  isWalkKey,
  lookDelta,
  walkInput,
} from "./input.js";

describe("isWalkKey", () => {
  // Recognizes WASD and arrow keys as movement keys.
  it("recognizes WASD and arrow keys", () => {
    for (const code of WALK_KEYS) assert.equal(isWalkKey(code), true);
  });

  // Ignores unrelated keys such as Space or Enter.
  it("rejects non-movement keys", () => {
    assert.equal(isWalkKey("Space"), false);
    assert.equal(isWalkKey("Enter"), false);
    assert.equal(isWalkKey("KeyR"), false);
  });
});

describe("lookDelta", () => {
  // Scales horizontal and vertical drag pixels into negative yaw and pitch radians.
  it("converts drag pixels into yaw and pitch radians", () => {
    assert.deepEqual(lookDelta(10, -20), [-10 * LOOK_RAD_PER_PX, 20 * LOOK_RAD_PER_PX]);
    assert.deepEqual(lookDelta(0, 0), [-0, -0]);
  });
});

describe("walkInput", () => {
  // Returns zero motion when no keys are held.
  it("returns zero axes when no keys are held", () => {
    assert.deepEqual(walkInput([]), { forward: 0, strafe: 0, turn: 0 });
  });

  // Maps WASD and arrow keys to forward, strafe and turn axes.
  it("maps movement and turn keys to axes", () => {
    assert.deepEqual(walkInput(["KeyW", "KeyD", "ArrowLeft"]), { forward: 1, strafe: 1, turn: 1 });
    assert.deepEqual(walkInput(["ArrowDown", "KeyA", "ArrowRight"]), { forward: -1, strafe: -1, turn: -1 });
  });

  // Cancels opposing keys pressed simultaneously.
  it("cancels opposite movement keys", () => {
    assert.deepEqual(walkInput(["KeyW", "KeyS", "KeyA", "KeyD", "ArrowLeft", "ArrowRight"]), {
      forward: 0,
      strafe: 0,
      turn: 0,
    });
  });
});

describe("bindDragLook", () => {
  // Emits look deltas only for the active pointer between pointerdown and pointerup.
  it("tracks active pointer drag and ignores other pointers", () => {
    const handlers = {};
    let captured = null;
    const canvas = {
      setPointerCapture: (id) => { captured = id; },
      addEventListener: (type, fn) => { handlers[type] = fn; },
    };
    const looks = [];
    bindDragLook(canvas, (dy, dp) => looks.push([dy, dp]));

    handlers.pointermove({ pointerId: 1, clientX: 50, clientY: 50 });
    assert.equal(looks.length, 0);

    handlers.pointerdown({ pointerId: 1, clientX: 100, clientY: 200 });
    assert.equal(captured, 1);
    handlers.pointermove({ pointerId: 2, clientX: 120, clientY: 220 });
    assert.equal(looks.length, 0);

    handlers.pointermove({ pointerId: 1, clientX: 110, clientY: 180 });
    assert.deepEqual(looks, [[-10 * LOOK_RAD_PER_PX, 20 * LOOK_RAD_PER_PX]]);

    handlers.pointerup({ pointerId: 1 });
    handlers.pointermove({ pointerId: 1, clientX: 150, clientY: 150 });
    assert.equal(looks.length, 1);
  });
});

describe("bindWalkKeys", () => {
  // Steps movement while keys are held, ignores INPUT targets, and stops on keyup or blur.
  it("drives step loop while movement keys are held and ignores inputs", () => {
    const handlers = {};
    const win = { addEventListener: (type, fn) => { handlers[type] = fn; } };
    const queued = [];
    const steps = [];
    let clock = 1000;
    bindWalkKeys(win, (input, dt) => steps.push({ input, dt }), {
      raf: (fn) => { queued.push(fn); return queued.length; },
      now: () => clock,
    });

    // Ignored when typing inside an input element.
    let prevented = false;
    handlers.keydown({ code: "KeyW", target: { tagName: "INPUT" }, preventDefault: () => { prevented = true; } });
    assert.equal(prevented, false);
    assert.equal(queued.length, 0);

    // Holding W starts the loop and delivers clamped dt.
    handlers.keydown({ code: "KeyW", target: { tagName: "CANVAS" }, preventDefault: () => { prevented = true; } });
    assert.equal(prevented, true);
    assert.equal(queued.length, 1);
    queued.shift()(1020);
    assert.deepEqual(steps, [{ input: { forward: 1, strafe: 0, turn: 0 }, dt: 0.02 }]);

    // Blur clears held keys so the next tick exits cleanly.
    handlers.blur();
    queued.shift()(1040);
    assert.equal(steps.length, 1);
    assert.equal(queued.length, 0);
  });
});
