import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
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
      draw: async () => {},
      surfaces: { start: () => { surfacesStarted = true; } },
      settleRtGi: async (_e, _d, opts) => { settleSkip = opts.skip; },
      warmHistory: (_e, _v, _c, _s, cb) => cb(),
      writeReadoutsFn: () => {},
      perf,
    });

    assert.deepEqual(perf.names(), ["flagship:first-picture", "flagship:ready"]);
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(lastFrameMs, 65);
    assert.equal(exec.rtGiEnabled, false);
    assert.equal(drawSyncCount, 1);
    assert.equal(settleSkip, true);
    assert.equal(surfacesStarted, true);
    assert.equal(view.history().length, 2);
  });
});
