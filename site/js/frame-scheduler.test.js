import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { createFrameScheduler } from "./frame-scheduler.js";

function makeFakeRaf() {
  let nextId = 1;
  const pending = new Map();
  const cancelled = [];
  return {
    pending,
    cancelled,
    raf(fn) {
      const id = nextId++;
      pending.set(id, fn);
      return id;
    },
    cancelRaf(id) {
      cancelled.push(id);
      pending.delete(id);
    },
    tick(ts = 16.6) {
      const entries = [...pending.entries()];
      pending.clear();
      for (const [, fn] of entries) {
        fn(ts);
      }
      return entries.length;
    },
  };
}

function makeDeferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("createFrameScheduler", () => {
  // Coalesces 50 redraw requests before a single animation frame into exactly 1 draw call.
  it("frame_scheduler_coalesces_many_requests_into_one_draw_per_frame", () => {
    const fake = makeFakeRaf();
    let draws = 0;
    const scheduler = createFrameScheduler({
      draw: () => {
        draws += 1;
      },
      raf: fake.raf,
      cancelRaf: fake.cancelRaf,
    });

    for (let i = 0; i < 50; i += 1) {
      scheduler.requestRedraw();
    }
    assert.equal(fake.pending.size, 1);
    assert.equal(scheduler.isPending(), true);
    assert.equal(draws, 0);

    fake.tick(16.6);
    assert.equal(draws, 1);
    assert.equal(scheduler.isPending(), false);
    assert.equal(scheduler.isDrawing(), false);
  });

  // Deduplicates repeated beforeDraw hooks by identity and runs distinct hooks in registration order before draw.
  it("deduplicates repeated beforeDraw hooks and preserves distinct hook order", () => {
    const fake = makeFakeRaf();
    let order = [];
    const refit = () => { order = order.concat(["refit"]); };
    const sync = () => { order = order.concat(["sync"]); };
    const scheduler = createFrameScheduler({
      draw: () => { order = order.concat(["draw"]); },
      raf: fake.raf,
      cancelRaf: fake.cancelRaf,
    });

    for (let i = 0; i < 10; i += 1) {
      scheduler.requestRedraw(refit);
    }
    scheduler.requestRedraw(sync);
    scheduler.requestRedraw(refit);
    scheduler.requestRedraw();

    assert.deepEqual(order, []);
    fake.tick(33.3);
    assert.deepEqual(order, ["refit", "sync", "draw"]);
  });

  // Serializes async draws without overlap and coalesces redraws requested mid-flight into one follow-up frame.
  it("serializes async draw and coalesces mid-flight redraw requests into one follow-up frame", async () => {
    const fake = makeFakeRaf();
    const frames = [];
    let refits = 0;
    const refit = () => {
      refits += 1;
    };
    const scheduler = createFrameScheduler({
      draw: () => {
        const d = makeDeferred();
        frames.push(d);
        return d.promise;
      },
      raf: fake.raf,
      cancelRaf: fake.cancelRaf,
    });

    scheduler.requestRedraw();
    fake.tick(16);
    assert.equal(frames.length, 1);
    assert.equal(scheduler.isDrawing(), true);

    for (let i = 0; i < 8; i += 1) {
      scheduler.requestRedraw(refit);
    }
    assert.equal(fake.pending.size, 0);
    assert.equal(scheduler.isPending(), true);

    frames[0].resolve();
    await Promise.resolve();
    await Promise.resolve();

    assert.equal(scheduler.isDrawing(), false);
    assert.equal(fake.pending.size, 1);

    fake.tick(32);
    assert.equal(refits, 1);
    assert.equal(frames.length, 2);
    frames[1].resolve();
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(scheduler.isPending(), false);
    assert.equal(scheduler.isDrawing(), false);
  });

  // Awaits async beforeDraw hooks in order before executing subsequent hooks and draw.
  it("awaits async beforeDraw hooks before invoking draw", async () => {
    const fake = makeFakeRaf();
    let order = [];
    const gate = makeDeferred();
    const first = async () => {
      order = order.concat(["first-start"]);
      await gate.promise;
      order = order.concat(["first-end"]);
    };
    const second = () => {
      order = order.concat(["second"]);
    };
    const scheduler = createFrameScheduler({
      draw: () => {
        order = order.concat(["draw"]);
      },
      raf: fake.raf,
      cancelRaf: fake.cancelRaf,
    });

    scheduler.requestRedraw(first);
    scheduler.requestRedraw(second);
    fake.tick(16);
    assert.deepEqual(order, ["first-start"]);
    assert.equal(scheduler.isDrawing(), true);

    gate.resolve();
    await new Promise((r) => setTimeout(r, 0));
    assert.deepEqual(order, ["first-start", "first-end", "second", "draw"]);
    assert.equal(scheduler.isDrawing(), false);
  });

  // Cancels a pending animation frame, waits for any active async draw, and runs pending hooks immediately on drawNow.
  it("drawNow cancels pending animation frame drains active draw and runs pending hooks", async () => {
    const fake = makeFakeRaf();
    let events = [];
    const firstDraw = makeDeferred();
    let count = 0;
    const scheduler = createFrameScheduler({
      draw: () => {
        count += 1;
        events = events.concat([`draw-${count}`]);
        if (count === 1) return firstDraw.promise;
        return undefined;
      },
      raf: fake.raf,
      cancelRaf: fake.cancelRaf,
    });

    scheduler.requestRedraw(() => { events = events.concat(["hook-1"]); });
    assert.equal(fake.pending.size, 1);
    const firstDone = scheduler.drawNow();
    assert.equal(fake.cancelled.length, 1);
    assert.deepEqual(events, ["hook-1", "draw-1"]);

    scheduler.requestRedraw(() => { events = events.concat(["hook-2"]); });
    const secondDone = scheduler.drawNow();
    assert.equal(count, 1);

    firstDraw.resolve();
    await firstDone;
    await secondDone;
    assert.deepEqual(events, ["hook-1", "draw-1", "hook-2", "draw-2"]);
    assert.equal(scheduler.isPending(), false);
  });

  // Clears dirty state, queued hooks, and any scheduled animation frame when cancel is invoked.
  it("cancel clears dirty state pending hooks and scheduled animation frame", () => {
    const fake = makeFakeRaf();
    let calls = 0;
    const scheduler = createFrameScheduler({
      draw: () => {
        calls += 1;
      },
      raf: fake.raf,
      cancelRaf: fake.cancelRaf,
    });

    scheduler.requestRedraw(() => {
      calls += 10;
    });
    assert.equal(scheduler.isPending(), true);
    scheduler.cancel();
    assert.equal(scheduler.isPending(), false);
    assert.equal(fake.pending.size, 0);
    assert.equal(fake.cancelled.length, 1);
    fake.tick(16);
    assert.equal(calls, 0);
  });

  // Resets drawing state cleanly after both synchronous throws and rejected async draws.
  it("recovers cleanly after synchronous throw or rejected async draw", async () => {
    const fake = makeFakeRaf();
    let mode = "sync-throw";
    let okDraws = 0;
    const scheduler = createFrameScheduler({
      draw: () => {
        if (mode === "sync-throw") throw new Error("boom-sync");
        if (mode === "async-reject") return Promise.reject(new Error("boom-async"));
        okDraws += 1;
        return undefined;
      },
      raf: fake.raf,
      cancelRaf: fake.cancelRaf,
    });

    await assert.rejects(() => scheduler.drawNow(), /boom-sync/);
    assert.equal(scheduler.isDrawing(), false);

    mode = "async-reject";
    scheduler.requestRedraw();
    fake.tick(16);
    await new Promise((r) => setTimeout(r, 0));
    assert.equal(scheduler.isDrawing(), false);

    mode = "ok";
    scheduler.requestRedraw();
    fake.tick(32);
    assert.equal(okDraws, 1);
  });

  // Uses global requestAnimationFrame and cancelAnimationFrame defaults when no overrides are passed.
  it("uses global requestAnimationFrame and cancelAnimationFrame defaults when omitted", () => {
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancel = globalThis.cancelAnimationFrame;
    const fake = makeFakeRaf();
    globalThis.requestAnimationFrame = fake.raf;
    globalThis.cancelAnimationFrame = fake.cancelRaf;
    try {
      let draws = 0;
      const scheduler = createFrameScheduler({
        draw: () => {
          draws += 1;
        },
      });
      scheduler.requestRedraw();
      assert.equal(fake.pending.size, 1);
      scheduler.cancel();
      assert.equal(fake.cancelled.length, 1);

      scheduler.requestRedraw();
      fake.tick(16);
      assert.equal(draws, 1);
    } finally {
      globalThis.requestAnimationFrame = prevRaf;
      globalThis.cancelAnimationFrame = prevCancel;
    }
  });
});
