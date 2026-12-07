import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { MAX_STEPS_PER_FRAME, stepsFor, warmSteps } from "./stepping.js";

describe("stepsFor", () => {
  // A 60 Hz frame (about 16.7 ms) on a 1/60 s engine owes exactly one step and nothing left over.
  it("takes one step per frame at matching rates", () => {
    const { steps, owed } = stepsFor(0, 1000 / 60, 1 / 60);
    assert.equal(steps, 1);
    assert.ok(Math.abs(owed) < 1e-12);
  });

  // A frame shorter than one step takes none and carries the time forward to the next frame.
  it("carries part of a step forward", () => {
    const { steps, owed } = stepsFor(0, 10, 1 / 30);
    assert.equal(steps, 0);
    assert.ok(Math.abs(owed - 0.01) < 1e-12);
  });

  // A long stall is capped at the per-frame maximum, and the rest of the debt is forgiven.
  it("caps a stalled frame and forgives the rest", () => {
    const { steps, owed } = stepsFor(0, 5000, 1 / 60);
    assert.equal(steps, MAX_STEPS_PER_FRAME);
    assert.equal(owed, 0);
  });

  // A clock that runs backwards (it can, across tab switches) owes nothing rather than negative time.
  it("ignores negative elapsed time", () => {
    assert.deepEqual(stepsFor(0, -40, 1 / 60), { steps: 0, owed: 0 });
  });
});

describe("warmSteps", () => {
  // Four seconds of warm-up at 30 steps per second is 120 steps.
  it("converts seconds to whole steps", () => {
    assert.equal(warmSteps(4, 1 / 30), 120);
  });

  // No warm-up, or a nonsense step, means no warm-up steps.
  it("is zero without a warm-up", () => {
    assert.equal(warmSteps(0, 1 / 30), 0);
    assert.equal(warmSteps(3, 0), 0);
  });
});
