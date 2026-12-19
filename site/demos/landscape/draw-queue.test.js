import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createSerializedDrawer } from "./draw-queue.js";

describe("createSerializedDrawer", () => {
  // Runs a single render pass and resolves once it completes.
  it("runs a single draw to completion", async () => {
    let count = 0;
    const drawer = createSerializedDrawer(async () => {
      count += 1;
    });
    await drawer.draw();
    assert.equal(count, 1);
  });

  // Serializes overlapping draw calls so renderOnce never runs concurrently.
  it("never overlaps concurrent draw calls and waits for coalesced redraw", async () => {
    let inFlight = 0;
    let maxInFlight = 0;
    let started = 0;
    const gates = [];

    const drawer = createSerializedDrawer(async () => {
      started += 1;
      inFlight += 1;
      maxInFlight = Math.max(maxInFlight, inFlight);
      await new Promise((resolve) => gates.push(resolve));
      inFlight -= 1;
    });

    let p1Done = false;
    let p2Done = false;
    let p3Done = false;
    const p1 = drawer.draw().then(() => { p1Done = true; });
    const p2 = drawer.draw().then(() => { p2Done = true; });
    const p3 = drawer.draw().then(() => { p3Done = true; });

    assert.equal(started, 1);
    assert.equal(maxInFlight, 1);
    assert.equal(p1Done, false);

    gates.shift()();
    await p1;
    assert.equal(p1Done, true);
    assert.equal(p2Done, false);
    assert.equal(started, 2);

    gates.shift()();
    await Promise.all([p2, p3]);
    assert.equal(p2Done, true);
    assert.equal(p3Done, true);
    assert.equal(started, 2);
    assert.equal(maxInFlight, 1);
  });

  // Coalesces background schedule requests while a draw is in flight into one follow-up pass.
  it("coalesces background schedule calls behind an active draw", async () => {
    let calls = 0;
    const gates = [];
    const drawer = createSerializedDrawer(async () => {
      calls += 1;
      await new Promise((resolve) => gates.push(resolve));
    });

    const p1 = drawer.draw();
    drawer.schedule();
    drawer.schedule();
    assert.equal(calls, 1);

    gates.shift()();
    await p1;
    assert.equal(calls, 2);

    gates.shift()();
    await new Promise((r) => setTimeout(r, 0));
    assert.equal(calls, 2);
  });

  // Propagates render errors to awaiting callers and recovers cleanly for subsequent draws.
  it("propagates errors and recovers on the next draw", async () => {
    let failNext = true;
    let okCount = 0;
    const drawer = createSerializedDrawer(async () => {
      if (failNext) {
        failNext = false;
        throw new Error("boom");
      }
      okCount += 1;
    });

    await assert.rejects(() => drawer.draw(), /boom/);
    await drawer.draw();
    assert.equal(okCount, 1);
  });
});
