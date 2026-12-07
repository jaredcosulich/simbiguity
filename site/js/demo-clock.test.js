import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { MAX_FRAME, frameAdvance, preRunSlices } from "./demo-clock.js";

describe("frameAdvance", () => {
  // A live page runs the frame's real time times its speed: a 50 ms frame
  // at a minute a second is 3 simulated seconds.
  it("scales real time by the speed", () => {
    assert.equal(frameAdvance({ t: null, speed: 60 }, 0.05), 3);
  });

  // A long pause (a hidden tab) counts as at most MAX_FRAME, so the scene
  // does not leap ahead on return.
  it("caps a long frame at MAX_FRAME", () => {
    assert.equal(frameAdvance({ t: null, speed: 10 }, 5), MAX_FRAME * 10);
  });

  // A linked moment is held still: nothing to run.
  it("runs nothing while a linked moment is held", () => {
    assert.equal(frameAdvance({ t: 30, speed: 60 }, 0.05), null);
  });
});

describe("preRunSlices", () => {
  // 9000 s in hour slices is two whole hours and the half hour left.
  it("cuts a pre-run into slices with the remainder last", () => {
    assert.deepEqual(preRunSlices(9000, 3600), [3600, 3600, 1800]);
  });

  // No moment, or a zero one, needs no pre-run.
  it("returns nothing for a null or zero time", () => {
    assert.deepEqual(preRunSlices(null, 10), []);
    assert.deepEqual(preRunSlices(0, 10), []);
  });

  // A pre-run shorter than one slice is a single slice of itself.
  it("keeps a short pre-run whole", () => {
    assert.deepEqual(preRunSlices(4, 10), [4]);
  });
});
