import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  BUCKET_MS,
  FrameHistogram,
  FramePacer,
  GpuTimer,
  UPSCALER_QUALITY_SCALE,
  isValidDuration,
  markReadyAfterFirstFrame,
  publishPacerProbe,
  readGpuTimerMs,
  resolveViewportDimensions,
  startFrameLoop,
  summarizeHistogram,
} from "./frame-pacer.js";
import { buildPacerStats, resolvePacerScale } from "./frame-pacer-metrics.js";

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

  // A tier maxScale starts the pacer at that ceiling and prevents recovery from climbing above it.
  it("respects maxScale ceiling on startup and calm recovery", () => {
    const p = new FramePacer({ budgetMs: 16, minScale: 0.5, maxScale: 0.75, calmFrames: 2, recover: 0.25 });
    assert.equal(p.scale, 0.75);
    p.frame(500, 16);
    assert.equal(p.scale, 0.5);
    for (let i = 0; i < 10; i++) p.frame(1, 16);
    assert.equal(p.scale, 0.75);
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

  // Measured GPU frame time shrinks the scale even when JS cost and interval look cheap.
  it("shrinks scale when GPU timer exceeds budget", () => {
    const p = new FramePacer({ budgetMs: 16 });
    const scale = p.frame(2, 16, 32);
    assert.ok(Math.abs(scale - Math.sqrt(0.35)) < 1e-12);
    assert.equal(p.stats().gpuMs, 32);
  });

  // Non-number interval or non-finite gpuMs values are ignored cleanly without NaN.
  it("ignores non-number interval and invalid GPU timings", () => {
    const p = new FramePacer({ budgetMs: 16 });
    assert.equal(p.frame(4, "not-a-number", Number.NaN), 1);
    assert.equal(p.frame(4, null, -5), 1);
    assert.equal(p.stats().gpuMs, null);
  });

  // Records split step, encode, GPU and interval distributions as p50, p95, p99 and max, ignoring invalid inputs.
  it("tracks step encode GPU and interval percentiles and resets them", () => {
    const p = new FramePacer({ budgetMs: 16 });
    for (let i = 0; i < 19; i++) {
      p.frame(6, 16.5, 4, 2, 1.5);
    }
    p.frame(20, 32, 12.5, 9.25, 6.75);
    p.frame(5, 16, Number.NaN, -1, Number.POSITIVE_INFINITY);

    const s = p.stats();
    assert.equal(s.frames, 21);
    assert.equal(s.max, 20);
    assert.equal(s.stepP50, 2 + BUCKET_MS);
    assert.equal(s.stepP99, 9.25 + BUCKET_MS);
    assert.equal(s.stepMax, 9.25);
    assert.equal(s.encodeP50, 1.5 + BUCKET_MS);
    assert.equal(s.encodeP99, 6.75 + BUCKET_MS);
    assert.equal(s.encodeMax, 6.75);
    assert.equal(s.gpuP50, 4 + BUCKET_MS);
    assert.equal(s.gpuP99, 12.5 + BUCKET_MS);
    assert.equal(s.gpuMax, 12.5);
    assert.equal(s.intervalMax, 32);
    assert.equal(s.stepP95, 2 + BUCKET_MS);

    p.reset();
    const after = p.stats();
    assert.equal(after.stepP50, 0);
    assert.equal(after.stepMax, 0);
    assert.equal(after.encodeP50, 0);
    assert.equal(after.gpuP50, 0);
    assert.equal(after.gpuMax, 0);
    assert.equal(after.intervalMax, 0);
  });
});

describe("frame-pacer timing helpers", () => {
  // isValidDuration accepts zero and positive finite numbers and rejects negatives, NaN, Infinity, and non-numbers.
  it("validates finite non-negative durations", () => {
    assert.equal(isValidDuration(0), true);
    assert.equal(isValidDuration(4.25), true);
    assert.equal(isValidDuration(-0.1), false);
    assert.equal(isValidDuration(Number.NaN), false);
    assert.equal(isValidDuration(Number.POSITIVE_INFINITY), false);
    assert.equal(isValidDuration(null), false);
    assert.equal(isValidDuration("3"), false);
  });

  // summarizeHistogram returns zeroes for empty or missing histograms and exact p50, p95, p99, max once populated.
  it("summarizes empty and populated histograms with exact max", () => {
    assert.deepEqual(summarizeHistogram(null), { count: 0, p50: 0, p95: 0, p99: 0, max: 0 });
    const h = new FrameHistogram(50);
    assert.deepEqual(summarizeHistogram(h), { count: 0, p50: 0, p95: 0, p99: 0, max: 0 });
    for (let i = 0; i < 99; i++) h.add(3);
    h.add(142.5);
    const s = summarizeHistogram(h);
    assert.equal(s.count, 100);
    assert.equal(s.p50, 3 + BUCKET_MS);
    assert.equal(s.p95, 3 + BUCKET_MS);
    assert.equal(s.max, 142.5);
  });

  // publishPacerProbe attaches the pacer to an explicit target object and is a no-op when target is absent.
  it("publishes pacer on target object and ignores missing target", () => {
    const pacer = new FramePacer();
    const target = {};
    publishPacerProbe(pacer, target);
    assert.equal(target.__pacer, pacer);
    assert.doesNotThrow(() => publishPacerProbe(pacer, null));
    assert.doesNotThrow(() => publishPacerProbe(pacer, undefined));
  });

  // readGpuTimerMs uses poll when present, falls back to lastMs, and returns null when neither exists.
  it("reads GPU timer via poll or lastMs fallback without throwing", () => {
    assert.equal(readGpuTimerMs(null), null);
    assert.equal(readGpuTimerMs({ busy: () => false }), null);
    assert.equal(readGpuTimerMs({ poll: () => 6.25, lastMs: () => 99 }), 6.25);
    assert.equal(readGpuTimerMs({ lastMs: () => 4.5 }), 4.5);
  });
});

describe("GpuTimer", () => {
  // Gracefully disables itself when WebGL2 lacks EXT_disjoint_timer_query_webgl2.
  it("reports null when timer extension is absent", () => {
    const t = new GpuTimer({ getExtension: () => null });
    assert.equal(t.supported, false);
    t.begin();
    t.end();
    assert.equal(t.poll(), null);
  });

  // Reads completed nanosecond GPU queries into milliseconds and drops disjoint samples.
  it("measures completed GPU queries and discards disjoint events", () => {
    let disjoint = false;
    let available = true;
    let resultNs = 12_500_000;
    const deleted = [];
    const ext = { TIME_ELAPSED_EXT: 0x88bf, GPU_DISJOINT_EXT: 0x8fbb };
    const gl = {
      QUERY_RESULT_AVAILABLE: 1,
      QUERY_RESULT: 2,
      getExtension: (name) => (name === "EXT_disjoint_timer_query_webgl2" ? ext : null),
      createQuery: () => ({ id: deleted.length + 1 }),
      beginQuery: () => {},
      endQuery: () => {},
      getParameter: () => disjoint,
      getQueryParameter: (_q, p) => (p === 1 ? available : resultNs),
      deleteQuery: (q) => deleted.push(q),
    };
    const t = new GpuTimer(gl);
    assert.equal(t.supported, true);
    t.begin();
    t.end();
    assert.equal(t.poll(), 12.5);
    assert.equal(t.lastMs, 12.5);
    assert.equal(deleted.length, 1);

    disjoint = true;
    resultNs = 99_000_000;
    t.begin();
    t.end();
    assert.equal(t.poll(), null);
    assert.equal(t.lastMs, 12.5);

    disjoint = false;
    available = false;
    t.begin();
    t.end();
    assert.equal(t.poll(), null);
  });

  // Falls back to core WebGL2 fenceSync for frame-in-flight backpressure and coarse GPU timing.
  it("tracks WebGL2 fenceSync backpressure when timer query is absent", () => {
    let t = 10;
    let status = 0; // UNSIGNALED
    let flushed = 0;
    let deleted = 0;
    const gl = {
      SYNC_GPU_COMMANDS_COMPLETE: 1,
      SYNC_STATUS: 2,
      UNSIGNALED: 0,
      SIGNALED: 1,
      getExtension: () => null,
      fenceSync: () => ({ id: 1 }),
      getSyncParameter: () => status,
      deleteSync: () => { deleted += 1; },
      flush: () => { flushed += 1; },
    };
    const timer = new GpuTimer(gl, () => t);
    assert.equal(timer.supported, false);
    assert.equal(timer.hasFence, true);
    assert.equal(timer.busy(), false);

    timer.begin();
    timer.end();
    assert.equal(flushed, 1);
    assert.equal(timer.busy(), true);
    assert.equal(timer.poll(), null);

    t = 45;
    status = 1; // SIGNALED
    assert.equal(timer.busy(), false);
    assert.equal(deleted, 1);
    assert.equal(timer.poll(), 35);
    assert.equal(timer.poll(), null);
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

  // Slow drawn frames (CPU- or GPU-bound) yield to the compositor instead of re-entering rAF immediately.
  it("yields after slow drawn frames", () => {
    let t = 0;
    let queued = null;
    const via = [];
    const pacer = new FramePacer();
    startFrameLoop(
      () => { t += 80; },
      pacer,
      {
        raf: (fn) => { via.push("raf"); queued = fn; },
        yieldFrame: (fn) => { via.push("yield"); queued = fn; },
        now: () => t,
      },
    );
    queued();
    assert.deepEqual(via, ["raf", "yield"]);

    // A GPU-bound frame returns quickly in JS but arrives late on the next rAF.
    let t2 = 0;
    let queued2 = null;
    const via2 = [];
    startFrameLoop(
      () => { t2 += 2; },
      new FramePacer(),
      {
        raf: (fn) => { via2.push("raf"); queued2 = fn; },
        yieldFrame: (fn) => { via2.push("yield"); queued2 = fn; },
        now: () => t2,
      },
    );
    queued2();
    t2 += 120;
    queued2();
    assert.deepEqual(via2, ["raf", "raf", "yield"]);
  });

  // Skips submitting another frame while the previous GPU fence is still unsignaled.
  it("waits when gpuTimer reports busy", () => {
    const clock = fakeLoop();
    let busy = true;
    let drawn = 0;
    const gpuTimer = { busy: () => busy, poll: () => null };
    startFrameLoop(() => { drawn += 1; }, new FramePacer(), { ...clock, gpuTimer });
    clock.step(16);
    clock.step(16);
    assert.equal(drawn, 0);
    busy = false;
    clock.step(16);
    assert.equal(drawn, 1);
  });

  // A GPU timer without poll such as the WebGPU executor timer must not crash the pacer.
  it("frame_pacer_tolerates_timer_without_poll", () => {
    const runOnePacedFrame = ({ gpuTimer }) => {
      const clock = fakeLoop();
      const pacer = new FramePacer();
      const loop = startFrameLoop(() => {}, pacer, { ...clock, gpuTimer });
      clock.step(16);
      loop.stop();
      return pacer.stats();
    };
    const timer = { busy: () => false };
    let throws = 0;
    let stats = null;
    try {
      stats = runOnePacedFrame({ gpuTimer: timer });
    } catch {
      throws += 1;
    }
    assert.equal(throws, 0);
    assert.equal(stats.frames, 1);
    assert.equal(stats.gpuMs, null);
  });

  // Forwards stepMs and encodeMs recorded on the timing argument into both pacer stats and onTiming callback.
  it("forwards per-frame step and encode timings to pacer and onTiming", () => {
    const clock = fakeLoop();
    const pacer = new FramePacer();
    const reports = [];
    startFrameLoop(
      (_dt, _scale, timing) => {
        timing.stepMs = 3.5;
        timing.encodeMs = 1.25;
      },
      pacer,
      { ...clock, onTiming: (entry) => reports.push(entry) },
    );
    clock.step(16);
    assert.equal(reports.length, 1);
    assert.equal(reports[0].stepMs, 3.5);
    assert.equal(reports[0].encodeMs, 1.25);
    assert.equal(pacer.stats().stepMax, 3.5);
    assert.equal(pacer.stats().encodeMax, 1.25);
  });

  // Locks render scale via constructor or setScaleLock while keeping viewport output native.
  it("locks internal render scale and keeps display viewport native", () => {
    const pacer = new FramePacer({ scaleLock: UPSCALER_QUALITY_SCALE });
    assert.equal(pacer.scale, UPSCALER_QUALITY_SCALE);
    assert.equal(pacer.frame(40, 40), UPSCALER_QUALITY_SCALE);
    const vp = pacer.viewport(1280, 720, 1);
    assert.deepEqual(vp, resolveViewportDimensions(1280, 720, 1, UPSCALER_QUALITY_SCALE));
    assert.equal(pacer.stats().scaleLock, UPSCALER_QUALITY_SCALE);
    assert.equal(pacer.stats().upscaling, true);

    pacer.setScaleLock("auto");
    assert.equal(pacer.stats().scaleLock, null);
    assert.equal(pacer.setScaleLock(0.1), 0.5);
  });
});

describe("markReadyAfterFirstFrame", () => {
  // Defers setting document.body.dataset.ready until the injected requestAnimationFrame callback runs.
  it("sets dataset ready after the first animation frame callback", () => {
    const doc = { body: { dataset: {} } };
    let scheduled = null;
    markReadyAfterFirstFrame({
      doc,
      raf: (cb) => { scheduled = cb; },
    });
    assert.equal(doc.body.dataset.ready, undefined);
    assert.equal(typeof scheduled, "function");
    scheduled();
    assert.equal(doc.body.dataset.ready, "true");
  });

  // Sets dataset ready synchronously when requestAnimationFrame is unavailable and ignores missing document.
  it("falls back synchronously without raf and tolerates missing document", () => {
    const doc = { body: { dataset: {} } };
    markReadyAfterFirstFrame({ doc, raf: null });
    assert.equal(doc.body.dataset.ready, "true");
    assert.doesNotThrow(() => markReadyAfterFirstFrame({ doc: null, raf: null }));
    assert.doesNotThrow(() => markReadyAfterFirstFrame({ doc: {}, raf: null }));
  });
});

describe("FramePacer governor delegation and metrics helpers", () => {
  // Delegates render-scale decisions to an attached Rust governor callback and forwards cost, interval, and gpu timings.
  it("delegates scale decisions to attached governor callback", () => {
    const calls = [];
    const pacer = new FramePacer({
      governor: (timings) => {
        calls.push(timings);
        return 0.72;
      },
    });
    const next = pacer.frame(14.5, 16.6, 11.2);
    assert.equal(next, 0.72);
    assert.equal(pacer.scale, 0.72);
    assert.deepEqual(calls, [{ costMs: 14.5, intervalMs: 16.6, gpuMs: 11.2 }]);

    // Non-finite governor return keeps current scale instead of corrupting it.
    pacer.setGovernor(() => Number.NaN);
    assert.equal(pacer.frame(20, null, null), 0.72);

    // Manual scaleLock overrides the governor without invoking it.
    let invoked = false;
    pacer.setGovernor(() => { invoked = true; return 0.55; });
    pacer.setScaleLock(0.67);
    assert.equal(pacer.frame(30, 30, 30), 0.67);
    assert.equal(invoked, false);

    // Clearing the governor restores the built-in JS fallback stepRenderScale.
    pacer.setScaleLock("auto");
    pacer.setGovernor(null);
    assert.ok(pacer.frame(35, 35, null) < 0.67);
  });

  // Verifies resolvePacerScale and buildPacerStats handle both governed and fallback paths cleanly.
  it("resolves pacer scale and builds stats snapshots directly", () => {
    const governed = resolvePacerScale({
      governor: ({ costMs }) => (costMs > 20 ? 0.6 : 1.0),
      scale: 1.0,
      scaleLock: null,
      calm: 5,
      minScale: 0.5,
      maxScale: 1.0,
      budgetMs: 16.67,
      calmFrames: 30,
      recover: 0.02,
      costMs: 25,
      intervalMs: 25,
      gpuMs: null,
      late: true,
    });
    assert.deepEqual(governed, { scale: 0.6, calm: 5 });

    const pacer = new FramePacer();
    pacer.frame(8, 16, 6, 2, 1);
    const stats = buildPacerStats(pacer);
    assert.equal(stats.frames, 1);
    assert.equal(stats.gpuMs, 6);
    assert.equal(stats.stepMax, 2);
    assert.equal(stats.encodeMax, 1);
  });
});
