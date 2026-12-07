import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { TICK_SLICE, tickSlices } from "./hold.js";

const sum = (xs) => xs.reduce((a, b) => a + b, 0);

describe("tickSlices", () => {
  // A quarter of a second is two full 0.1 s ticks and a short one of
  // 0.05 s, so the held moment lands exactly on t, not past it.
  it("splits a hold into full ticks and a short last one", () => {
    const ticks = tickSlices(0.25);
    assert.equal(ticks.length, 3);
    assert.equal(ticks[0], 0.1);
    assert.equal(ticks[1], 0.1);
    assert.ok(Math.abs(ticks[2] - 0.05) < 1e-12);
  });

  // However long the hold, the ticks add back up to it and none is
  // longer than the bridge allows.
  it("adds up to the hold and never exceeds the slice", () => {
    const ticks = tickSlices(3);
    assert.ok(Math.abs(sum(ticks) - 3) < 1e-9);
    assert.ok(ticks.every((dt) => dt > 0 && dt <= TICK_SLICE));
  });

  // A hold shorter than one slice is a single tick of exactly that length.
  it("runs a short hold as one tick", () => {
    assert.deepEqual(tickSlices(0.04), [0.04]);
  });

  // A hold of zero, a negative one or a missing one runs nothing.
  it("runs nothing for a zero, negative or missing hold", () => {
    assert.deepEqual(tickSlices(0), []);
    assert.deepEqual(tickSlices(-1), []);
    assert.deepEqual(tickSlices(Number.NaN), []);
  });

  // A broken slice length would loop forever; it runs nothing instead.
  it("refuses a slice that is not positive", () => {
    assert.deepEqual(tickSlices(1, 0), []);
  });
});
