import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createGiSettleController,
  finishInitialFlagshipBoot,
  markPerformance,
  replayGovernorHash,
  syncQualityToExecutor,
} from "./quality.js";

function makeFakePerf() {
  const entries = [];
  return {
    mark(name) {
      entries.push(name);
    },
    names() {
      return [...entries];
    },
  };
}

function makeRecorder() {
  const items = [];
  return {
    record(item) {
      items.push(item);
    },
    all() {
      return [...items];
    },
  };
}

function makeFakeReplayView(readouts = { giScale: 0.5, giSamples: 0.5, useProbeGi: true, qualityRung: "probe-gi" }) {
  const log = [];
  return {
    step(f, s, dt) {
      log.push(["step", f, s, Math.round(dt * 60)]);
    },
    reportFrameMs(ms) {
      log.push(["report", ms]);
    },
    readouts() {
      return readouts;
    },
    history() {
      return [...log];
    },
  };
}

describe("markPerformance", () => {
  // Emits named performance marks when performance.mark exists and no-ops safely otherwise.
  it("records performance marks and ignores missing performance objects", () => {
    const perf = makeFakePerf();
    assert.equal(markPerformance("flagship:first-picture", perf), true);
    assert.equal(markPerformance("flagship:ready", null), false);
    assert.equal(markPerformance("flagship:noop", {}), false);
    assert.deepEqual(perf.names(), ["flagship:first-picture"]);
  });
});

describe("syncQualityToExecutor", () => {
  // Forwards GI scale and samples to WebGPU executor, toggles RT GI off during probe fallback, and updates indirect label.
  it("applies quality ladder parameters to WebGPU executor and indirect readout", () => {
    const indEl = { textContent: "" };
    const doc = { getElementById: (id) => (id === "r-indirect" ? indEl : null) };
    const exec = {
      backend: "webgpu",
      rtGiEnabled: true,
      giQuality: null,
      setGiQuality(q) { this.giQuality = q; },
      setRtGiEnabled(on) { this.rtGiEnabled = on; },
      isRtGiFrameActive() { return this.rtGiEnabled; },
    };
    let currentReadouts = { giScale: 0.5, giSamples: 0.5, useProbeGi: true };
    const view = { readouts: () => currentReadouts };

    const r1 = syncQualityToExecutor(doc, exec, view, { baked: false }, false);
    assert.equal(r1.useProbeGi, true);
    assert.deepEqual(exec.giQuality, { giScale: 0.5, giSamples: 0.5 });
    assert.equal(exec.rtGiEnabled, false);
    assert.equal(indEl.textContent, "Live probes (governor)");

    // Standing still restores RT GI when useProbeGi returns to false.
    currentReadouts = { giScale: 1.0, giSamples: 1.0, useProbeGi: false };
    const r2 = syncQualityToExecutor(doc, exec, view, { baked: false }, false);
    assert.equal(r2.useProbeGi, false);
    assert.deepEqual(exec.giQuality, { giScale: 1.0, giSamples: 1.0 });
    assert.equal(exec.rtGiEnabled, true);
    assert.equal(indEl.textContent, "WebGPU ReSTIR GI");
  });

  // Respects forceProbes and baked mode without re-enabling RT GI and handles WebGL2 executors safely.
  it("leaves RT GI untouched under forceProbes baked mode or WebGL2 backend", () => {
    const indEl = { textContent: "" };
    const doc = { getElementById: () => indEl };
    let toggled = 0;
    const exec = {
      backend: "webgpu",
      rtGiEnabled: false,
      setGiQuality() {},
      setRtGiEnabled() { toggled += 1; },
      isRtGiFrameActive: () => false,
    };
    const view = { readouts: () => ({ giScale: 1.0, giSamples: 1.0, useProbeGi: false }) };

    syncQualityToExecutor(doc, exec, view, { baked: false }, true);
    syncQualityToExecutor(doc, exec, view, { baked: true }, false);
    assert.equal(toggled, 0);
    assert.equal(indEl.textContent, "Baked lightmaps");

    const glExec = { backend: "webgl2" };
    syncQualityToExecutor(doc, glExec, view, { baked: false }, false);
    assert.equal(indEl.textContent, "Live probes");
  });
});

describe("replayGovernorHash", () => {
  // Replays deterministic walk and still sequences through view.step and view.reportFrameMs.
  it("replays walk and still frame budgets and returns last reported frame ms", () => {
    const view = makeFakeReplayView();
    assert.equal(replayGovernorHash(view, null), 0);
    const lastMs = replayGovernorHash(view, {
      walk: { ms: 65, frames: 2 },
      still: { ms: 30, frames: 1 },
    });
    assert.equal(lastMs, 30);
    assert.deepEqual(view.history(), [
      ["step", 1, 0, 1],
      ["report", 65],
      ["step", 1, 0, 1],
      ["report", 65],
      ["step", 0, 0, 1],
      ["report", 30],
    ]);
  });

  // Replays optional calm walking phase between walk overload and still frames.
  it("replays optional calm walking phase after walk overload", () => {
    const view = makeFakeReplayView();
    const lastMs = replayGovernorHash(view, {
      walk: { ms: 165, frames: 1 },
      calm: { ms: 3, frames: 2 },
      still: null,
    });
    assert.equal(lastMs, 3);
    assert.deepEqual(view.history(), [
      ["step", 1, 0, 1],
      ["report", 165],
      ["step", 1, 0, 1],
      ["report", 3],
      ["step", 1, 0, 1],
      ["report", 3],
    ]);
  });
});

describe("finishInitialFlagshipBoot", () => {
  // Emits first-picture and ready marks, skips RT GI settling when governor fell back to probes, and starts surface streaming.
  it("emits boot marks replays governor hash and marks body ready", async () => {
    const indEl = { textContent: "" };
    const doc = {
      body: { dataset: {} },
      getElementById: (id) => (id === "r-indirect" ? indEl : null),
    };
    const perf = makeFakePerf();
    const view = makeFakeReplayView();
    let lastFrameMs = 0;
    let drawCount = 0;
    let drawSyncCount = 0;
    let settleSkip = null;
    let surfacesStarted = false;
    const exec = {
      backend: "webgpu",
      rtGiEnabled: true,
      setGiQuality() {},
      setRtGiEnabled(on) { this.rtGiEnabled = on; },
      isRtGiFrameActive() { return this.rtGiEnabled; },
    };

    await finishInitialFlagshipBoot({
      doc,
      exec,
      view,
      state: { mode: "room", baked: false },
      canvas: {},
      lockedScale: null,
      forceProbes: false,
      govReplay: { walk: { ms: 65, frames: 1 }, still: null },
      getLastFrameMs: () => lastFrameMs,
      setLastFrameMs: (ms) => { lastFrameMs = ms; },
      drawSync: () => { drawSyncCount += 1; },
      draw: async () => { drawCount += 1; },
      surfaces: { start: () => { surfacesStarted = true; } },
      loc: { search: "", hash: "" },
      settleRtGiProgressive: (_e, _d, opts) => {
        settleSkip = opts.skip;
        opts.onDone?.({ ran: 0, total: 0, cancelled: false });
        return { cancel() {}, isActive: () => false, promise: Promise.resolve({ ran: 0, total: 0, cancelled: false }) };
      },
      warmHistory: (_e, _v, _c, _s, cb) => cb(),
      writeReadoutsFn: () => {},
      perf,
    });

    assert.deepEqual(perf.names(), ["flagship:first-picture", "flagship:ready"]);
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(doc.body.dataset.giSettled, "true");
    assert.equal(lastFrameMs, 65);
    assert.equal(exec.rtGiEnabled, false);
    assert.equal(drawCount, 1);
    assert.equal(drawSyncCount, 0);
    assert.equal(settleSkip, true);
    assert.equal(surfacesStarted, true);
    assert.equal(view.history().length, 2);
  });

  // Marks body ready and starts surface streaming before progressive RT GI settles on default loads, and updates giSettled on completion or cancellation.
  it("marks ready and starts surfaces before background progressive GI settle", async () => {
    const events = makeRecorder();
    const stages = makeRecorder();
    const doc = { body: { dataset: {} }, getElementById: () => null };
    const perf = makeFakePerf();
    const view = makeFakeReplayView({ giScale: 1, giSamples: 1, useProbeGi: false, qualityRung: "full" });
    const exec = { backend: "webgpu", isRtGiFrameActive: () => true };
    let capturedOpts = null;
    let receivedHandle = null;
    const fakeHandle = { cancel() {}, isActive: () => true, promise: Promise.resolve() };

    const handle = await finishInitialFlagshipBoot({
      doc,
      exec,
      view,
      state: { mode: "room", baked: false },
      canvas: {},
      lockedScale: null,
      forceProbes: false,
      govReplay: null,
      getLastFrameMs: () => 8,
      setLastFrameMs: () => {},
      drawSync: () => { events.record("drawSync"); },
      draw: async () => { events.record("draw"); },
      surfaces: { start: () => { events.record(`surfaces:ready=${doc.body.dataset.ready}`); } },
      loc: { search: "", hash: "" },
      settleRtGiProgressive: (_e, _step, opts) => {
        events.record(`progressive:ready=${doc.body.dataset.ready}`);
        capturedOpts = opts;
        return fakeHandle;
      },
      onSettleHandle: (h) => { receivedHandle = h; },
      onStage: (s, d) => stages.record([s, d ?? null]),
      warmHistory: () => {},
      writeReadoutsFn: () => {},
      perf,
    });

    assert.equal(handle, fakeHandle);
    assert.equal(receivedHandle, fakeHandle);
    assert.deepEqual(events.all(), ["draw", "surfaces:ready=true", "progressive:ready=true"]);
    assert.equal(doc.body.dataset.giSettled, "settling");
    assert.deepEqual(perf.names(), ["flagship:first-picture", "flagship:ready"]);
    assert.deepEqual(stages.all(), [["first-frame", null], ["settling-gi", null]]);

    capturedOpts.onProgress({ completed: 3, total: 16 });
    capturedOpts.onDone({ ran: 15, total: 16, cancelled: false });
    assert.equal(doc.body.dataset.giSettled, "true");
    assert.deepEqual(perf.names(), ["flagship:first-picture", "flagship:ready", "flagship:gi-settled"]);
    assert.deepEqual(stages.all().slice(-2), [["settling-gi", { completed: 3, total: 16 }], ["ready", null]]);

    // Cancellation path records giSettled=cancelled without emitting a duplicate gi-settled mark.
    capturedOpts.onDone({ ran: 2, total: 16, cancelled: true });
    assert.equal(doc.body.dataset.giSettled, "cancelled");
  });

  // Preserves blocking RT GI settlement before dataset.ready when #giFrames=N is specified, and falls back to drawSync if draw is absent.
  it("blocks before ready when giFrames hash override is set and supports drawSync fallback", async () => {
    const events = makeRecorder();
    const doc = { body: { dataset: {} }, getElementById: () => null };
    const perf = makeFakePerf();
    const view = makeFakeReplayView({ giScale: 1, giSamples: 1, useProbeGi: false, qualityRung: "full" });
    const exec = { backend: "webgpu", isRtGiFrameActive: () => true };

    const handle = await finishInitialFlagshipBoot({
      doc,
      exec,
      view,
      state: { mode: "room", baked: false },
      canvas: {},
      lockedScale: null,
      forceProbes: false,
      govReplay: null,
      getLastFrameMs: () => 8,
      setLastFrameMs: () => {},
      drawSync: () => { events.record("drawSync"); },
      draw: null,
      surfaces: { start: () => { events.record(`surfaces:ready=${doc.body.dataset.ready}`); } },
      loc: { search: "", hash: "#giFrames=16" },
      settleRtGi: async () => { events.record(`blockingSettle:ready=${doc.body.dataset.ready ?? "unset"}`); },
      settleRtGiProgressive: () => { throw new Error("should not run progressive settle with #giFrames"); },
      warmHistory: () => {},
      writeReadoutsFn: () => {},
      perf,
    });

    assert.equal(handle, null);
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(doc.body.dataset.giSettled, "true");
    assert.deepEqual(events.all(), ["drawSync", "blockingSettle:ready=unset", "surfaces:ready=true"]);
  });

  // Skips static upscaler history warmup and replays motion frames before marking ready when motionReplay is active.
  it("skips static warmup and runs motion replay in progressive and blocking boot paths", async () => {
    const events = makeRecorder();
    const doc = { body: { dataset: {} }, getElementById: () => null };
    const view = makeFakeReplayView({ giScale: 1, giSamples: 1, useProbeGi: false, qualityRung: "full" });
    const exec = { backend: "webgpu", isRtGiFrameActive: () => false };
    const motion = { frames: 3, fwd: 0.5, str: 0.8, yawDeg: 0, dt: 0.025 };

    await finishInitialFlagshipBoot({
      doc,
      exec,
      view,
      state: { mode: "room", baked: false },
      canvas: {},
      lockedScale: 0.75,
      forceProbes: false,
      govReplay: null,
      motionReplay: motion,
      getLastFrameMs: () => 10,
      setLastFrameMs: () => {},
      drawSync: () => {},
      draw: async () => { events.record("draw"); },
      surfaces: { start: () => { events.record("surfaces"); } },
      loc: { search: "", hash: "" },
      settleRtGiProgressive: () => ({ cancel() {}, isActive: () => false }),
      warmHistory: () => { events.record("warmHistory"); },
      replayMotion: (_e, _v, _c, m, warmed, cb) => {
        events.record(`replay:${m.frames}:warmed=${warmed}`);
        cb();
      },
      writeReadoutsFn: () => { events.record("writeReadouts"); },
      perf: makeFakePerf(),
    });
    assert.deepEqual(events.all(), ["draw", "replay:3:warmed=false", "writeReadouts", "surfaces"]);

    // Blocking #giFrames path also skips warmHistory and runs replayMotion before ready.
    const blockEvents = makeRecorder();
    const doc2 = { body: { dataset: {} }, getElementById: () => null };
    await finishInitialFlagshipBoot({
      doc: doc2,
      exec: { backend: "webgpu", isRtGiFrameActive: () => true },
      view,
      state: { mode: "room", baked: false },
      canvas: {},
      lockedScale: 0.75,
      forceProbes: false,
      govReplay: null,
      motionReplay: motion,
      getLastFrameMs: () => 10,
      setLastFrameMs: () => {},
      drawSync: () => {},
      draw: async () => { blockEvents.record("draw"); },
      surfaces: { start: () => { blockEvents.record("surfaces"); } },
      loc: { search: "", hash: "#giFrames=8" },
      settleRtGi: async () => { blockEvents.record("settleRtGi"); },
      settleRtGiProgressive: () => { throw new Error("must block"); },
      warmHistory: () => { blockEvents.record("warmHistory"); },
      replayMotion: (_e, _v, _c, m, warmed, cb) => {
        blockEvents.record(`replay:${m.frames}:warmed=${warmed}`);
        cb();
      },
      writeReadoutsFn: () => { blockEvents.record("writeReadouts"); },
      perf: makeFakePerf(),
    });
    assert.equal(doc2.body.dataset.ready, "true");
    assert.deepEqual(blockEvents.all(), ["draw", "settleRtGi", "replay:3:warmed=false", "writeReadouts", "surfaces"]);
  });
});

describe("createGiSettleController", () => {
  // Cancels previous progressive settle handles on replace or cancel and switches to blocking settle when #giFrames is set.
  it("manages progressive settle lifecycle cancellation and blocking override", async () => {
    const stages = makeRecorder();
    let cancelledCount = 0;
    let blockingCalls = 0;
    let activeFlag = true;
    const makeHandle = () => ({
      cancel() { cancelledCount += 1; activeFlag = false; },
      isActive: () => activeFlag,
      promise: Promise.resolve(),
    });
    const controller = createGiSettleController({
      exec: { isRtGiFrameActive: () => true },
      draw: async () => {},
      settleStep: async () => {},
      loc: { search: "", hash: "" },
      onStage: (s, d) => stages.record([s, d ?? null]),
      settleRtGi: async () => { blockingCalls += 1; },
      settleRtGiProgressive: (_e, _s, opts) => {
        opts.onProgress({ completed: 2, total: 12 });
        opts.onDone({ ran: 1, total: 12, cancelled: false });
        return makeHandle();
      },
    });

    assert.equal(controller.isActive(), false);
    const h1 = await controller.start({ alreadyRendered: true });
    assert.ok(h1);
    assert.equal(controller.isActive(), true);
    assert.deepEqual(stages.all(), [["settling-gi", { completed: 2, total: 12 }], ["ready", null]]);

    // Replacing with a new handle cancels the prior handle; cancel() clears it.
    const h2 = makeHandle();
    activeFlag = true;
    controller.replace(h2);
    assert.equal(cancelledCount, 1);
    controller.cancel();
    assert.equal(cancelledCount, 2);
    assert.equal(controller.isActive(), false);

    // Blocking controller delegates to settleRtGi when #giFrames=N is active.
    const blockingController = createGiSettleController({
      exec: { isRtGiFrameActive: () => true },
      draw: async () => {},
      loc: { search: "", hash: "#giFrames=8" },
      settleRtGi: async () => { blockingCalls += 1; },
      settleRtGiProgressive: () => { throw new Error("must block"); },
    });
    assert.equal(await blockingController.start({ alreadyRendered: true }), null);
    assert.equal(blockingCalls, 1);
  });
});
