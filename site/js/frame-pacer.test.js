import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BUCKET_MS, FrameHistogram, FramePacer, startFrameLoop } from "./frame-pacer.js";

describe("FrameHistogram", () => {
  // A histogram with nothing in it has no percentiles: 0, not NaN.
  it("reads zero when empty", () => {
    assert.equal(new FrameHistogram().percentile(0.5), 0);
  });

  // Percentiles read to the top of the bucket: 98 frames of 4 ms and two
  // of 30 ms have a median of 4.25 ms (the 4.00–4.25 bucket) but a p99 of
  // 30.25 ms. The average, 4.5 ms, would hide the two slow frames.
  it("reports p50 and p99 to the top of their bucket", () => {
    const h = new FrameHistogram();
    for (let i = 0; i < 98; i++) h.add(4);
    h.add(30);
    h.add(30);
    assert.equal(h.percentile(0.5), 4 + BUCKET_MS);
    assert.equal(h.percentile(0.99), 30 + BUCKET_MS);
    assert.equal(h.count, 100);
  });

  // Times past the last bucket are kept in it and negative times in the
  // first, so a 2-second stall still counts as a (very) slow frame.
  it("clamps times outside its range into the end buckets", () => {
    const h = new FrameHistogram(10);
    h.add(2000);
    h.add(-1);
    assert.equal(h.percentile(1), h.buckets.length * BUCKET_MS);
    assert.equal(h.percentile(0.5), BUCKET_MS);
  });

  // Reset empties every bucket.
  it("forgets everything on reset", () => {
    const h = new FrameHistogram();
    h.add(5);
    h.reset();
    assert.equal(h.count, 0);
    assert.equal(h.percentile(0.5), 0);
  });
});

describe("FramePacer", () => {
  // Cheap frames leave the scale at 1: the safety net does nothing on a
  // calm scene.
  it("keeps full resolution while frames are cheap", () => {
    const p = new FramePacer({ budgetMs: 16 });
    for (let i = 0; i < 50; i++) assert.equal(p.frame(4, 16), 1);
  });

  // A frame costing 32 ms on a 16 ms budget is twice over. Pixel work
  // goes with area, so the next frame is drawn at sqrt(0.7 × 16 / 32) ≈
  // 0.59 of the pixels per axis, aiming at 70 % of the budget.
  it("shrinks the scale by the square root of the overload", () => {
    const p = new FramePacer({ budgetMs: 16 });
    assert.ok(Math.abs(p.frame(32, 16) - Math.sqrt(0.35)) < 1e-12);
  });

  // However heavy the frame, the scale never drops below minScale.
  it("never shrinks below the minimum scale", () => {
    const p = new FramePacer({ budgetMs: 16, minScale: 0.5 });
    for (let i = 0; i < 5; i++) p.frame(500, 16);
    assert.equal(p.scale, 0.5);
  });

  // A GPU-bound frame shows no JavaScript cost, only a late next frame:
  // an interval of 40 ms on a 16 ms budget shrinks the scale too.
  it("shrinks on a late interval even when the cost is small", () => {
    const p = new FramePacer({ budgetMs: 16 });
    assert.ok(p.frame(2, 40) < 1);
  });

  // After calmFrames calm frames the scale grows back by `recover` per
  // frame, up to 1 and no further.
  it("recovers after enough calm frames", () => {
    const p = new FramePacer({ budgetMs: 16, calmFrames: 3, recover: 0.25, minScale: 0.5 });
    p.frame(500, 16);
    assert.equal(p.scale, 0.5);
    p.frame(1, 16);
    p.frame(1, 16);
    assert.equal(p.scale, 0.5);
    assert.equal(p.frame(1, 16), 0.75);
    assert.equal(p.frame(1, 16), 1);
    assert.equal(p.frame(1, 16), 1);
  });

  // Once ten intervals have shown the display's rhythm (≈ 6.9 ms at
  // 144 Hz), a frame that arrives over 1.5 refresh intervals late counts
  // as one dropped frame, and stats report the refresh and the drop.
  it("counts dropped frames against the measured refresh", () => {
    const p = new FramePacer({ budgetMs: 1000 / 144 });
    for (let i = 0; i < 12; i++) p.frame(1, 6.9);
    assert.equal(p.dropped, 0);
    p.frame(1, 14);
    const s = p.stats();
    assert.equal(s.dropped, 1);
    assert.equal(s.refreshMs, 7);
    assert.equal(s.frames, 13);
  });

  // Before any interval is seen there is no refresh to report: 0, not
  // Infinity; reset forgets the histograms and drops but keeps the scale.
  it("reports no refresh before measuring and resets cleanly", () => {
    const p = new FramePacer();
    assert.equal(p.stats().refreshMs, 0);
    p.frame(500, null);
    const scale = p.scale;
    p.reset();
    assert.equal(p.stats().frames, 0);
    assert.equal(p.stats().dropped, 0);
    assert.equal(p.scale, scale);
  });
});

/** A fake clock and requestAnimationFrame the test steps by hand. */
function fakeLoop() {
  let t = 0;
  let queued = null;
  return {
    raf: (f) => { queued = f; },
    now: () => t,
    step(ms, workMs = 0) {
      t += ms;
      const f = queued;
      queued = null;
      const at = t;
      f && f();
      t = at + workMs;
    },
  };
}

describe("startFrameLoop", () => {
  // Every frame gets real seconds since the last one (0 the first time)
  // and the pacer's current scale.
  it("passes seconds since the last frame and the scale", () => {
    const clock = fakeLoop();
    const seen = [];
    const pacer = new FramePacer();
    startFrameLoop((dt, scale) => seen.push([dt, scale]), pacer, clock);
    clock.step(0);
    clock.step(16);
    clock.step(8);
    assert.deepEqual(seen, [[0, 1], [0.016, 1], [0.008, 1]]);
    assert.equal(pacer.stats().frames, 3);
  });

  // A frame that drew nothing (onFrame returned false) is not measured,
  // so a paused page neither fills the histogram nor moves the scale.
  it("does not record idle frames", () => {
    const clock = fakeLoop();
    const pacer = new FramePacer();
    startFrameLoop(() => false, pacer, clock);
    for (let i = 0; i < 5; i++) clock.step(16);
    assert.equal(pacer.stats().frames, 0);
  });

  // stop ends the loop: no more frames are run.
  it("stops when asked", () => {
    const clock = fakeLoop();
    let n = 0;
    const loop = startFrameLoop(() => { n += 1; }, new FramePacer(), clock);
    clock.step(16);
    loop.stop();
    clock.step(16);
    clock.step(16);
    assert.equal(n, 1);
  });
});
