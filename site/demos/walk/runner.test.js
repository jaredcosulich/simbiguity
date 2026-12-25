import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyWalkState,
  createWalkLoop,
  IDLE_SAVE_FRAMES,
  INITIAL_SETTLE_STEPS,
  isWalkMoving,
  SLOW_FRAME_MS,
} from "./runner.js";
import { SETTLE_STEPS, START, STEP } from "./state.js";

function fakeWalk(readouts = { grounded: true, speed: 0, verticalSpeed: 0, moving: 0 }) {
  const calls = [];
  let current = { ...readouts };
  return {
    calls,
    setReadouts(next) { current = { ...current, ...next }; },
    resetProps() { calls.push(["resetProps"]); },
    setPose(x, y, z, yaw, pitch) { calls.push(["setPose", x, y, z, yaw, pitch]); },
    setInput(f, s) { calls.push(["setInput", f, s]); },
    look(dy, dp) { calls.push(["look", dy, dp]); },
    push() { calls.push(["push"]); },
    advance(dt) { calls.push(["advance", dt]); return dt > 0 ? 1 : 0; },
    readouts() { return current; },
  };
}

describe("isWalkMoving", () => {
  // Returns false when the walker is grounded, stationary, and all props are at rest.
  it("reports false when grounded and at rest", () => {
    assert.equal(isWalkMoving({ grounded: true, speed: 0, verticalSpeed: 0, moving: 0 }), false);
  });

  // Returns true when airborne, walking, falling, or when any prop is still moving.
  it("reports true for airborne, speed, vertical speed, or moving props", () => {
    assert.equal(isWalkMoving({ grounded: false, speed: 0, verticalSpeed: 0, moving: 0 }), true);
    assert.equal(isWalkMoving({ grounded: true, speed: 0.01, verticalSpeed: 0, moving: 0 }), true);
    assert.equal(isWalkMoving({ grounded: true, speed: 0, verticalSpeed: -0.02, moving: 0 }), true);
    assert.equal(isWalkMoving({ grounded: true, speed: 0, verticalSpeed: 0, moving: 2 }), true);
  });
});

describe("applyWalkState", () => {
  // A bare starting view runs initial settle steps and settles eye adaptation before frame 1.
  it("settles initial props on a bare default view", () => {
    const walk = fakeWalk();
    walk.stepExposure = (dt) => { walk.calls.push(["stepExposure", dt]); };
    let wet = null;
    applyWalkState(walk, { at: START, walk: 0, steps: 0, wet: 0, push: false, then: null }, (w) => { wet = w; });
    assert.equal(wet, 0);
    const advances = walk.calls.filter(([op]) => op === "advance");
    assert.equal(advances.length, INITIAL_SETTLE_STEPS);
    assert.deepEqual(walk.calls.filter(([op]) => op === "stepExposure"), [["stepExposure", 5.0]]);
  });

  // A deep-linked push or wet-ramp view advances by zero first instead of pre-settling, then replays steps and then-pose.
  it("replays push, walk steps, and then pose without pre-settling", () => {
    const walk = fakeWalk();
    const then = { x: 1, y: 2, z: 3, yaw: 45, pitch: -10 };
    applyWalkState(
      walk,
      { at: START, walk: 1, steps: 5, wet: 0.5, push: true, then },
      () => {},
    );
    const advances = walk.calls.filter(([op]) => op === "advance");
    assert.equal(advances.length, 1 + 5 + SETTLE_STEPS + 1);
    assert.equal(advances[0][1], 0);
    assert.ok(walk.calls.some(([op]) => op === "push"));
    assert.deepEqual(walk.calls.filter(([op]) => op === "setPose").at(-1), ["setPose", 1, 2, 3, 45, -10]);
  });
});

describe("createWalkLoop", () => {
  // Skips redrawing while idle and never overwrites deep-linked hashes unless the user moved.
  it("skips idle draws and preserves deep-linked hashes", () => {
    const walk = fakeWalk();
    const held = new Set();
    let draws = 0;
    let saves = 0;
    const loop = createWalkLoop({
      walk,
      held,
      draw: () => { draws += 1; return 4; },
      remember: () => { saves += 1; },
      raf: () => {},
      yieldFrame: () => {},
    });
    loop.clearDirty();
    for (let i = 1; i <= IDLE_SAVE_FRAMES + 5; i++) loop.tick(i * 16);
    assert.equal(draws, 0);
    assert.equal(saves, 0);
  });

  // Draws when user motion occurs and saves the pose once idle reaches the settle threshold.
  it("draws on user input and saves pose after settling", () => {
    const walk = fakeWalk();
    const held = new Set();
    let draws = 0;
    let saves = 0;
    const loop = createWalkLoop({
      walk,
      held,
      draw: () => { draws += 1; return 4; },
      remember: () => { saves += 1; },
      raf: () => {},
      yieldFrame: () => {},
    });
    loop.markUserMoved();
    loop.tick(16);
    assert.equal(draws, 1);
    for (let i = 2; i <= IDLE_SAVE_FRAMES + 2; i++) loop.tick(i * 16);
    assert.equal(draws, 1);
    assert.equal(saves, 1);
  });

  // Yields to the browser compositor when a software WebGL frame exceeds the slow threshold.
  it("yields after slow frames instead of tight rAF loops", () => {
    const walk = fakeWalk();
    let rafCount = 0;
    let yieldCount = 0;
    const loop = createWalkLoop({
      walk,
      held: new Set(),
      draw: () => SLOW_FRAME_MS + 20,
      remember: () => {},
      raf: () => { rafCount += 1; },
      yieldFrame: () => { yieldCount += 1; },
    });
    loop.tick(16);
    assert.equal(yieldCount, 1);
    assert.equal(rafCount, 0);
  });

  // Steps eye auto-exposure while idle and only redraws WebGL when EV drifts by at least 0.02 stops.
  it("steps exposure while idle and gates redraws by EV drift", () => {
    let ev100 = 10.0;
    const walk = fakeWalk({ grounded: true, speed: 0, verticalSpeed: 0, moving: 0, ev100 });
    walk.stepExposure = (dt) => {
      walk.calls.push(["stepExposure", dt]);
      ev100 += 0.015;
      walk.setReadouts({ ev100 });
    };
    let draws = 0;
    const loop = createWalkLoop({
      walk,
      held: new Set(),
      draw: () => { draws += 1; return 4; },
      remember: () => {},
      raf: () => {},
      yieldFrame: () => {},
    });
    loop.clearDirty();
    loop.tick(16);
    assert.equal(draws, 0);
    loop.tick(32);
    assert.equal(draws, 1);
    assert.equal(walk.calls.filter(([op]) => op === "stepExposure").length, 2);
  });

  // Passes real elapsed time (clamped to 5 s) to idle stepExposure so slow software-WebGL frames converge without starving captures.
  it("uses real elapsed time for idle exposure on slow frames", () => {
    const walk = fakeWalk({ grounded: true, speed: 0, verticalSpeed: 0, moving: 0, ev100: 10.0 });
    walk.stepExposure = (dt) => { walk.calls.push(["stepExposure", dt]); };
    const loop = createWalkLoop({
      walk,
      held: new Set(),
      draw: () => 4,
      remember: () => {},
      raf: () => {},
      yieldFrame: () => {},
    });
    loop.clearDirty();
    loop.tick(100);
    loop.tick(2600);
    loop.tick(12600);
    const dts = walk.calls.filter(([op]) => op === "stepExposure").map(([, dt]) => dt);
    assert.deepEqual(dts, [STEP, 2.5, 5.0]);
  });

  // Reports every rAF timestamp to onVsync before stepping or drawing.
  it("invokes onVsync with each animation frame timestamp", () => {
    const walk = fakeWalk();
    let vsyncs = [];
    const loop = createWalkLoop({
      walk,
      held: new Set(),
      draw: () => 2,
      remember: () => {},
      raf: () => {},
      yieldFrame: () => {},
      onVsync: (ts) => {
        vsyncs = vsyncs.concat([ts]);
      },
    });
    loop.clearDirty();
    loop.tick(16.7);
    loop.tick(33.4);
    assert.deepEqual(vsyncs, [16.7, 33.4]);
  });
});
