import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DEFAULT_DEMO_GI_SCALE,
  formatGiBackendLabel,
  formatGiPerPassSummary,
  formatGiStageTooltip,
  readGiOptsFromLocation,
  settleDemoRtGi,
  settleDemoRtGiProgressive,
  shouldBlockOnGiSettle,
  shouldUseRtGi,
  syncDemoRtGi,
  syncGiScaleFromLocation,
} from "./wgpu-gi-demo.js";

describe("readGiOptsFromLocation", () => {
  // Verifies default parsing returns probe override disabled and null frame count and scale when URL params are empty.
  it("returns defaults for empty search and hash strings", () => {
    assert.deepEqual(readGiOptsFromLocation("", ""), {
      forceProbes: false,
      giFrames: null,
      giScale: null,
    });
  });

  // Verifies hash parameters override query parameters and clamp giFrames into 1..256 and giScale into 0.25..1.
  it("parses gi mode giFrames and giScale with hash taking precedence", () => {
    assert.deepEqual(readGiOptsFromLocation("?gi=probes&giFrames=999&giScale=2.5", ""), {
      forceProbes: true,
      giFrames: 256,
      giScale: 1.0,
    });
    assert.deepEqual(readGiOptsFromLocation("?gi=probes&giFrames=4&giScale=0.5", "#gi=rt&giFrames=20&giScale=1"), {
      forceProbes: false,
      giFrames: 20,
      giScale: 1.0,
    });
    assert.deepEqual(readGiOptsFromLocation("?giScale=0.1", ""), {
      forceProbes: false,
      giFrames: null,
      giScale: 0.25,
    });
    assert.deepEqual(readGiOptsFromLocation("?giFrames=0&giScale=0", "#giFrames=bad&giScale=nope"), {
      forceProbes: false,
      giFrames: null,
      giScale: null,
    });
  });
});

describe("syncDemoRtGi", () => {
  // Verifies WebGL2 executors are untouched and return false without packing trace scenes.
  it("returns false immediately for non-WebGPU executors", async () => {
    let packed = 0;
    const ok = await syncDemoRtGi(
      { backend: "webgl2" },
      { packTraceScene: () => { packed += 1; return new Uint8Array(128); } },
    );
    assert.equal(ok, false);
    assert.equal(packed, 0);
  });

  // Verifies full and refit uploads respect forceProbes giScale overrides and record refit telemetry on WebGPU executors.
  it("uploads full or refit trace packets on WebGPU forwards giScale and records refit ms", async () => {
    const prevProbe = globalThis.__browserBenchProbe;
    const origNow = performance.now;
    let fakeClock = 100;
    performance.now = () => {
      fakeClock += 3.5;
      return fakeClock;
    };
    globalThis.__browserBenchProbe = {
      count: 0,
      lastSample: null,
      recordGiSample(giMs, stageMs, refitMs) {
        this.count += 1;
        this.lastSample = { giMs, stageMs, refitMs };
      },
    };
    try {
      const exec = {
        backend: "webgpu",
        rtGiEnabled: false,
        rtGiScale: undefined,
        uploadCount: 0,
        lastUploadBytes: 0,
        lastUploadOpts: null,
        giEngine: {
          refitRecordCount: 0,
          lastRefitMs: null,
          recordRefitMs(ms) {
            this.refitRecordCount += 1;
            this.lastRefitMs = ms;
          },
        },
        setRtGiEnabled(v) { this.rtGiEnabled = v; },
        setRtGiScale(s) { this.rtGiScale = s; },
        lastGiGpuMs: () => 2.2,
        lastGiStageMs: () => ({ restirMs: 1.2, denoiseMs: 0.8 }),
        async uploadTraceScene(b, opts) {
          this.uploadCount += 1;
          this.lastUploadBytes = b.byteLength;
          this.lastUploadOpts = opts;
        },
      };
      const view = {
        packTraceScene: () => new Uint8Array(160),
        refitTraceScene: () => new Uint8Array(96),
      };

      const fullOk = await syncDemoRtGi(exec, view, "full", { location: { search: "", hash: "" } });
      assert.equal(fullOk, true);
      assert.equal(exec.rtGiEnabled, true);
      assert.equal(exec.rtGiScale, DEFAULT_DEMO_GI_SCALE);
      assert.equal(exec.lastUploadOpts.giScale, 0.5);
      assert.equal(exec.uploadCount, 1);
      assert.equal(exec.lastUploadBytes, 160);

      const refitOk = await syncDemoRtGi(exec, view, "refit", { location: { search: "", hash: "#giScale=1" } });
      assert.equal(refitOk, true);
      assert.equal(exec.rtGiEnabled, true);
      assert.equal(exec.rtGiScale, 1.0);
      assert.equal(exec.lastUploadOpts.giScale, 1.0);
      assert.equal(exec.uploadCount, 2);
      assert.equal(exec.lastUploadBytes, 96);
      assert.equal(exec.giEngine.refitRecordCount, 1);
      assert.equal(exec.giEngine.lastRefitMs, 3.5);
      assert.equal(globalThis.__browserBenchProbe.count, 1);
      assert.equal(globalThis.__browserBenchProbe.lastSample.giMs, 2.2);
      assert.equal(globalThis.__browserBenchProbe.lastSample.refitMs, 3.5);

      const probeOk = await syncDemoRtGi(exec, view, "full", { location: { search: "?gi=probes", hash: "" } });
      assert.equal(probeOk, false);
      assert.equal(exec.rtGiEnabled, false);
      assert.equal(exec.uploadCount, 2);

      const offOk = await syncDemoRtGi(exec, view, "full", { enabled: false, location: { search: "", hash: "" } });
      assert.equal(offOk, false);
      assert.equal(exec.rtGiEnabled, false);
      assert.equal(exec.uploadCount, 2);
    } finally {
      performance.now = origNow;
      globalThis.__browserBenchProbe = prevProbe;
    }
  });

  // Verifies shouldUseRtGi reflects WebGPU backend, uploadTraceScene support, enabled flag, and gi=probes override.
  it("reports shouldUseRtGi accurately for WebGPU WebGL2 enabled and probe overrides", () => {
    const wgpu = { backend: "webgpu", uploadTraceScene: async () => {} };
    assert.equal(shouldUseRtGi(wgpu, { location: { search: "", hash: "" } }), true);
    assert.equal(shouldUseRtGi(wgpu, { enabled: false, location: { search: "", hash: "" } }), false);
    assert.equal(shouldUseRtGi(wgpu, { location: { search: "?gi=probes", hash: "" } }), false);
    assert.equal(shouldUseRtGi(wgpu, { location: { search: "", hash: "#gi=probes" } }), false);
    assert.equal(shouldUseRtGi({ backend: "webgl2", uploadTraceScene: async () => {} }), false);
    assert.equal(shouldUseRtGi({ backend: "webgpu" }), false);
  });

  // Verifies syncDemoRtGi triggers lazy bakeProbes on gi=probes, uses pre-packed traceBytes, and prefers zero-copy views.
  it("triggers lazy bakeProbes accepts pre-packed traceBytes and uses zero-copy views", async () => {
    const exec = {
      backend: "webgpu",
      rtHistory: [],
      ensureCount: 0,
      uploadSizes: [],
      setRtGiEnabled(v) { this.rtHistory.push(v); },
      async ensureGiEngine() { this.ensureCount += 1; },
      async uploadTraceScene(b) { this.uploadSizes.push(b.byteLength); },
    };
    const view = {
      bakedCount: 0,
      packViewCount: 0,
      refitViewCount: 0,
      async bakeProbes() { this.bakedCount += 1; },
      packTraceSceneView() { this.packViewCount += 1; return new Uint8Array(128); },
      refitTraceSceneView() { this.refitViewCount += 1; return new Uint8Array(96); },
      packTraceScene() { throw new Error("should prefer traceBytes or zero-copy view"); },
    };

    assert.equal(
      await syncDemoRtGi(exec, view, "full", { location: { search: "", hash: "#gi=probes" } }),
      false,
    );
    assert.equal(view.bakedCount, 1);
    assert.equal(
      await syncDemoRtGi(exec, view, "full", {
        traceBytes: new Uint8Array(112),
        location: { search: "", hash: "" },
      }),
      true,
    );
    assert.equal(await syncDemoRtGi(exec, view, "full", { location: { search: "", hash: "" } }), true);
    assert.equal(await syncDemoRtGi(exec, view, "refit", { location: { search: "", hash: "" } }), true);
    assert.deepEqual(exec.rtHistory, [false, true, true, true]);
    assert.equal(exec.ensureCount, 2);
    assert.equal(view.packViewCount, 1);
    assert.equal(view.refitViewCount, 1);
    assert.deepEqual(exec.uploadSizes, [112, 128, 96]);
  });
});

describe("settleDemoRtGi and formatGiBackendLabel", () => {
  // Verifies settleDemoRtGi runs the expected number of convergence frames for software, hardware, and URL overrides.
  it("runs convergence frames based on adapter kind, alreadyRendered, and giFrames override", async () => {
    const swExec = {
      backend: "webgpu",
      adapterInfo: { isFallbackAdapter: true },
      isRtGiFrameActive: () => true,
    };
    const hwExec = {
      backend: "webgpu",
      adapterInfo: { isFallbackAdapter: false },
      isRtGiFrameActive: () => true,
    };
    let count = 0;
    const step = () => { count += 1; };

    assert.equal(await settleDemoRtGi(swExec, step, { location: { search: "", hash: "" } }), 6);
    assert.equal(await settleDemoRtGi(swExec, step, { alreadyRendered: true, location: { search: "", hash: "" } }), 5);
    assert.equal(await settleDemoRtGi(hwExec, step, { location: { search: "", hash: "#giFrames=10" } }), 10);
    assert.equal(await settleDemoRtGi(hwExec, step, { skip: true, location: { search: "", hash: "" } }), 0);
    assert.equal(count, 21);
  });

  // Verifies formatGiBackendLabel formats WebGPU ReSTIR GI timings, WebGPU probes, and WebGL2 fallbacks.
  it("formats concise backend labels with optional GPU milliseconds", () => {
    assert.equal(
      formatGiBackendLabel({ backend: "webgpu", isRtGiFrameActive: () => true, lastGiGpuMs: () => 2.46 }),
      "WebGPU ReSTIR GI (2.5 ms)",
    );
    assert.equal(
      formatGiBackendLabel({ backend: "webgpu", isRtGiFrameActive: () => true, lastGiGpuMs: () => null }),
      "WebGPU ReSTIR GI",
    );
    assert.equal(
      formatGiBackendLabel({ backend: "webgpu", isRtGiFrameActive: () => false }),
      "WebGPU probes",
    );
    assert.equal(formatGiBackendLabel({ backend: "webgl2" }), "CPU probes (WebGL2)");
  });

  // Verifies formatGiStageTooltip formats trace denoise optional upsample probes and refit timings cleanly.
  it("formats per-stage GI breakdown tooltips and handles missing stages", () => {
    assert.equal(formatGiStageTooltip(null), "");
    assert.equal(
      formatGiStageTooltip({ restirMs: 1.44, denoiseMs: 0.76, upsampleMs: 0, probesMs: 0, refitMs: null }),
      "trace 1.4 ms · denoise 0.8 ms",
    );
    assert.equal(
      formatGiStageTooltip({ restirMs: 1.5, denoiseMs: 0.9, upsampleMs: 0.2, probesMs: 0.3, refitMs: 1.1 }),
      "trace 1.5 ms · denoise 0.9 ms · upsample 0.2 ms · probes 0.3 ms · refit 1.1 ms",
    );
  });

  // Verifies formatGiPerPassSummary formats per-pass maps collapsing atrous passes and falls back cleanly on missing data.
  it("formats compact per-pass GI summaries and handles fallback and empty inputs", () => {
    assert.equal(formatGiPerPassSummary(null), "–");
    assert.equal(formatGiPerPassSummary(undefined), "–");
    assert.equal(
      formatGiPerPassSummary({
        perPassMs: {
          "gi-probe-trace": 0.42,
          "gi-restir-initial": 3.14,
          "gi-restir-temporal": 0.21,
          "gi-restir-spatial": 0.85,
          "dn-temporal": 0.18,
          "dn-atrous-0": 0.1,
          "dn-atrous-1": 0.1,
          "dn-atrous-2": 0.1,
          "dn-atrous-3": 0.1,
          "dn-upsample": 0.24,
        },
      }),
      "probes 0.4 · init 3.1 · temp 0.2 · spat 0.8 · dnT 0.2 · atr×4 0.4 · up 0.2 ms",
    );
    assert.equal(
      formatGiPerPassSummary({
        perPassMs: {
          "gi-restir-initial": 2.0,
          "custom-pass": 0.5,
          "bad-val": NaN,
        },
      }),
      "init 2.0 · custom-pass 0.5 ms",
    );
    assert.equal(
      formatGiPerPassSummary({ restirMs: 1.2, denoiseMs: 0.4, upsampleMs: 0, probesMs: 0, refitMs: null }),
      "trace 1.2 ms · denoise 0.4 ms",
    );
  });

  // Verifies syncGiScaleFromLocation ignores non-WebGPU backends and reports whether the GI scale actually changed.
  it("applies URL giScale changes on WebGPU executors and ignores WebGL2", () => {
    assert.equal(syncGiScaleFromLocation({ backend: "webgl2" }, { search: "", hash: "#giScale=1" }), false);
    const exec = {
      backend: "webgpu",
      rtGiScale: 0.5,
      setRtGiScale(s) { this.rtGiScale = s; },
    };
    assert.equal(syncGiScaleFromLocation(exec, { search: "", hash: "" }), false);
    assert.equal(exec.rtGiScale, 0.5);
    assert.equal(syncGiScaleFromLocation(exec, { search: "", hash: "#giScale=1" }), true);
    assert.equal(exec.rtGiScale, 1.0);
    assert.equal(syncGiScaleFromLocation(exec, { search: "", hash: "#giScale=1" }), false);
    assert.equal(syncGiScaleFromLocation(exec, { search: "", hash: "" }), true);
    assert.equal(exec.rtGiScale, 0.5);
  });
});

describe("shouldBlockOnGiSettle", () => {
  // Returns true only when giFrames is explicitly requested in query string or hash.
  it("detects explicit giFrames blocking overrides across query and hash", () => {
    assert.equal(shouldBlockOnGiSettle({ search: "", hash: "" }), false);
    assert.equal(shouldBlockOnGiSettle({ search: "?gi=probes", hash: "#preset=noon" }), false);
    assert.equal(shouldBlockOnGiSettle({ search: "?giFrames=0", hash: "#giFrames=bad" }), false);
    assert.equal(shouldBlockOnGiSettle({ search: "?giFrames=8", hash: "" }), true);
    assert.equal(shouldBlockOnGiSettle({ search: "", hash: "#preset=noon&giFrames=16" }), true);
  });
});

describe("settleDemoRtGiProgressive", () => {
  // Required acceptance test progressive_settle_yields_between_frames: runs at most one settle frame per rAF tick without overlapping async frames.
  it("progressive_settle_yields_between_frames", async () => {
    const pendingRaf = new Map();
    let nextRafId = 1;
    const raf = (fn) => {
      const id = nextRafId++;
      pendingRaf.set(id, fn);
      return id;
    };
    const cancelRaf = (id) => {
      pendingRaf.delete(id);
    };

    const hwExec = {
      backend: "webgpu",
      adapterInfo: { isFallbackAdapter: false },
      isRtGiFrameActive: () => true,
    };
    let inFlight = 0;
    let maxOverlap = 0;
    let framesInCurrentTick = 0;
    let maxFramesPerTick = 0;
    const progress = [];
    const doneResults = [];

    const handle = settleDemoRtGiProgressive(
      hwExec,
      async () => {
        framesInCurrentTick += 1;
        if (framesInCurrentTick > maxFramesPerTick) maxFramesPerTick = framesInCurrentTick;
        inFlight += 1;
        if (inFlight > maxOverlap) maxOverlap = inFlight;
        await Promise.resolve();
        inFlight -= 1;
      },
      {
        alreadyRendered: true,
        location: { search: "", hash: "" },
        raf,
        cancelRaf,
        onProgress: (p) => progress.push(p),
        onDone: (r) => doneResults.push(r),
      },
    );

    assert.equal(handle.isActive(), true);
    assert.equal(pendingRaf.size, 1);

    let ticks = 0;
    while (pendingRaf.size > 0 && ticks < 30) {
      ticks += 1;
      framesInCurrentTick = 0;
      assert.equal(pendingRaf.size, 1, "must schedule at most one rAF callback at a time");
      const [[id, fn]] = [...pendingRaf.entries()];
      pendingRaf.delete(id);
      fn(ticks * 16.6);
      await new Promise((r) => setTimeout(r, 0));
    }

    const result = await handle.promise;
    assert.equal(maxFramesPerTick, 1, "at most 1 settle frame per rAF tick");
    assert.equal(maxOverlap, 1, "async settle frames must never overlap");
    assert.equal(ticks, 15);
    assert.equal(handle.isActive(), false);
    assert.deepEqual(result, { ran: 15, total: 16, cancelled: false });
    assert.deepEqual(doneResults, [{ ran: 15, total: 16, cancelled: false }]);
    assert.equal(progress.length, 15);
    assert.deepEqual(progress[0], { ran: 1, completed: 2, total: 16 });
    assert.deepEqual(progress[14], { ran: 15, completed: 16, total: 16 });
  });

  // Cancels pending animation frame callbacks cleanly on user input without scheduling additional settle frames.
  it("cancels progressive settle cleanly while queued or mid frame", async () => {
    const pendingRaf = new Map();
    const cancelledIds = [];
    let nextId = 1;
    const raf = (fn) => {
      const id = nextId++;
      pendingRaf.set(id, fn);
      return id;
    };
    const cancelRaf = (id) => {
      cancelledIds.push(id);
      pendingRaf.delete(id);
    };

    const exec = {
      backend: "webgpu",
      adapterInfo: { isFallbackAdapter: false },
      isRtGiFrameActive: () => true,
    };
    let releaseStep = null;
    let steps = 0;
    const handle = settleDemoRtGiProgressive(
      exec,
      () => {
        steps += 1;
        return new Promise((resolve) => { releaseStep = resolve; });
      },
      { alreadyRendered: true, hardwareFrames: 10, location: { search: "", hash: "" }, raf, cancelRaf },
    );

    // Trigger tick 1, then cancel while stepFn is in flight.
    const [[id1, fn1]] = [...pendingRaf.entries()];
    pendingRaf.delete(id1);
    fn1(16.6);
    await Promise.resolve();
    assert.equal(steps, 1);
    handle.cancel();
    handle.cancel();
    releaseStep();
    await new Promise((r) => setTimeout(r, 0));

    const midRes = await handle.promise;
    assert.deepEqual(midRes, { ran: 0, total: 10, cancelled: true });
    assert.equal(handle.isActive(), false);
    assert.equal(pendingRaf.size, 0);

    // Cancelling before the first tick cancels the queued rAF id immediately.
    const handle2 = settleDemoRtGiProgressive(
      exec,
      () => { steps += 1; },
      { hardwareFrames: 8, location: { search: "", hash: "" }, raf, cancelRaf },
    );
    assert.equal(pendingRaf.size, 1);
    handle2.cancel();
    assert.equal(pendingRaf.size, 0);
    assert.equal(cancelledIds.length, 1);
    assert.deepEqual(await handle2.promise, { ran: 0, total: 8, cancelled: true });
  });

  // Handles inactive RT GI, skip, already-satisfied frame counts, mid-run RT GI disable, and step errors cleanly.
  it("handles skip inactive RT GI mid run disable and step rejection cleanly", async () => {
    const done = [];
    const inactive = settleDemoRtGiProgressive(
      { backend: "webgl2", isRtGiFrameActive: () => false },
      () => { throw new Error("should not step"); },
      { onDone: (r) => done.push(r) },
    );
    assert.equal(inactive.isActive(), false);
    assert.deepEqual(await inactive.promise, { ran: 0, total: 0, cancelled: false });

    const single = settleDemoRtGiProgressive(
      { backend: "webgpu", isRtGiFrameActive: () => true },
      () => { throw new Error("should not step when alreadyRendered satisfies giFrames=1"); },
      { alreadyRendered: true, location: { search: "", hash: "#giFrames=1" } },
    );
    assert.deepEqual(await single.promise, { ran: 0, total: 1, cancelled: false });

    // RT GI toggling off before the tick finishes cleanly without cancellation.
    let rtActive = true;
    const queued = [];
    const toggledHandle = settleDemoRtGiProgressive(
      { backend: "webgpu", isRtGiFrameActive: () => rtActive },
      () => { throw new Error("should not step after RT GI disables"); },
      { location: { search: "", hash: "" }, raf: (fn) => { queued.push(fn); return queued.length; }, cancelRaf: () => {} },
    );
    rtActive = false;
    queued.shift()(16.6);
    assert.deepEqual(await toggledHandle.promise, { ran: 0, total: 16, cancelled: false });

    // Step rejection resolves with cancelled=true instead of leaking an unhandled rejection.
    const errQueue = [];
    const errHandle = settleDemoRtGiProgressive(
      { backend: "webgpu", isRtGiFrameActive: () => true },
      async () => { throw new Error("gpu step failed"); },
      { location: { search: "", hash: "" }, raf: (fn) => { errQueue.push(fn); return errQueue.length; }, cancelRaf: () => {} },
    );
    errQueue.shift()(16.6);
    assert.deepEqual(await errHandle.promise, { ran: 0, total: 16, cancelled: true });
    assert.equal(done.length, 1);
  });
});
