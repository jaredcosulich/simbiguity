import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createBootTimer } from "./boot-timer.js";

describe("createBootTimer", () => {
  // Verifies mark and measure record rounded millisecond durations on the timings bag.
  it("records marks and rounded millisecond durations", () => {
    const perfApi = {
      calls: [],
      mark(name) {
        this.calls.push(["mark", name]);
      },
      measure(name, start, end) {
        this.calls.push(["measure", name, start, end]);
        return { name, duration: 14.5678 };
      },
    };
    const timer = createBootTimer(perfApi);

    timer.mark("demo:start");
    timer.mark("demo:end");
    timer.measure("demo:total", "demo:start", "demo:end");

    assert.deepEqual(perfApi.calls, [
      ["mark", "demo:start"],
      ["mark", "demo:end"],
      ["measure", "demo:total", "demo:start", "demo:end"],
    ]);
    assert.equal(timer.timings["demo:total"], 14.57);
  });

  // Verifies non-finite or missing measure return values are ignored rather than storing NaN.
  it("ignores non-finite or empty measure results", () => {
    let idx = 0;
    const responses = [null, { duration: Number.NaN }, { duration: Number.POSITIVE_INFINITY }, { duration: 0 }];
    const timer = createBootTimer({
      mark() {},
      measure() {
        return responses[idx++];
      },
    });

    timer.measure("null-res", "a", "b");
    timer.measure("nan-res", "a", "b");
    timer.measure("inf-res", "a", "b");
    timer.measure("zero-res", "a", "b");

    assert.deepEqual(timer.timings, { "zero-res": 0 });
  });

  // Verifies null, undefined, and throwing Performance implementations never break startup.
  it("tolerates missing or throwing performance APIs", () => {
    const nullTimer = createBootTimer(null);
    assert.doesNotThrow(() => nullTimer.mark("a"));
    assert.doesNotThrow(() => nullTimer.measure("m", "a", "b"));
    assert.deepEqual(nullTimer.timings, {});

    const partialTimer = createBootTimer({});
    assert.doesNotThrow(() => partialTimer.mark("a"));
    assert.doesNotThrow(() => partialTimer.measure("m", "a", "b"));
    assert.deepEqual(partialTimer.timings, {});

    const throwingTimer = createBootTimer({
      mark() {
        throw new Error("mark failed");
      },
      measure() {
        throw new Error("measure failed");
      },
    });
    assert.doesNotThrow(() => throwingTimer.mark("a"));
    assert.doesNotThrow(() => throwingTimer.measure("m", "a", "b"));
    assert.deepEqual(throwingTimer.timings, {});
  });
});
