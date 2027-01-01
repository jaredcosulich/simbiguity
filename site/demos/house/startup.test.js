import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  HOUSE_DEFERRED_GL_PROGRAMS,
  HOUSE_GL_SHADERS,
  HOUSE_INITIAL_GL_PROGRAMS,
  HOUSE_WGSL_SHADERS,
  createHouseBootTimer,
  createHouseGiSettleController,
  finishInitialHouseBoot,
  houseDeferredPrewarmKeys,
  houseExecutorOptions,
  housePrewarmKeys,
  loadHouseBootResources,
  scheduleDeferredHousePrewarm,
} from "./startup.js";

function makeDoc() {
  return { body: { dataset: {} } };
}

function makeFakePerf() {
  const marks = [];
  const measures = [];
  let t = 100;
  const markTimes = new Map();
  return {
    marks,
    measures,
    perf: {
      mark(name) {
        t += 12.345;
        marks.push(name);
        markTimes.set(name, t);
      },
      measure(name, start, end) {
        const s = markTimes.get(start) ?? 0;
        const e = markTimes.get(end) ?? s;
        measures.push([name, start, end]);
        return { duration: e - s };
      },
    },
  };
}

describe("housePrewarmKeys and houseExecutorOptions", () => {
  // Verifies frame-0 WebGPU pipeline keys honor swapchain format and omit deferred motion blur.
  it("returns scoped frame-0 prewarm keys for default and custom formats", () => {
    const defKeys = housePrewarmKeys();
    assert.ok(defKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(defKeys.includes("4:rgba16float:4:1:0:1:1:0"));
    assert.equal(defKeys.includes("27:rgba16float:1:0:0:0:0:0"), false);

    const rgbaKeys = housePrewarmKeys("rgba8unorm");
    assert.ok(rgbaKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));

    const fallbackKeys = housePrewarmKeys("");
    assert.ok(fallbackKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
  });

  // Verifies deferred WebGPU keys and scoped executor options stay aligned with house shader lists.
  it("builds scoped executor options and deferred prewarm keys", () => {
    assert.deepEqual(houseDeferredPrewarmKeys(), ["27:rgba16float:1:0:0:0:0:0"]);
    const opts = houseExecutorOptions();
    assert.equal(opts.wgslShaderNames, HOUSE_WGSL_SHADERS);
    assert.equal(opts.glShaderNames, HOUSE_GL_SHADERS);
    assert.equal(opts.eagerPrograms, HOUSE_INITIAL_GL_PROGRAMS);
    assert.equal(opts.verifyShaders, false);
    assert.ok(HOUSE_WGSL_SHADERS.includes("pbr.wgsl"));
    assert.ok(HOUSE_GL_SHADERS.includes("pbr.frag"));
    assert.deepEqual(HOUSE_DEFERRED_GL_PROGRAMS, [27]);
    assert.deepEqual(opts.prewarmKeys("rgba8unorm"), housePrewarmKeys("rgba8unorm"));
  });
});

describe("scheduleDeferredHousePrewarm", () => {
  // Warms deferred WebGPU pipelines, WebGL2 programs, skips already-compiled programs, and tolerates errors/null.
  it("warms deferred pipelines on WebGPU and programs on WebGL2 safely", async () => {
    assert.equal(await scheduleDeferredHousePrewarm(null), false);
    assert.equal(await scheduleDeferredHousePrewarm({ backend: "unknown" }), false);

    const wgpuBatches = [];
    const wgpuOk = await scheduleDeferredHousePrewarm({
      backend: "webgpu",
      prewarmPipelines: async (keys) => {
        wgpuBatches.push(keys);
      },
    });
    assert.equal(wgpuOk, true);
    assert.deepEqual(wgpuBatches, [houseDeferredPrewarmKeys()]);

    const glCompiled = [];
    const glOk = await scheduleDeferredHousePrewarm({
      backend: "webgl2",
      programs: {},
      ensureProgramAsync: async (id) => {
        glCompiled.push(id);
      },
    });
    assert.equal(glOk, true);
    assert.deepEqual(glCompiled, [...HOUSE_DEFERRED_GL_PROGRAMS]);

    // Already-compiled program is skipped without calling ensureProgramAsync.
    let called = 0;
    const glCached = await scheduleDeferredHousePrewarm({
      backend: "webgl2",
      programs: { 27: {} },
      ensureProgramAsync: async () => {
        called += 1;
      },
    });
    assert.equal(glCached, true);
    assert.equal(called, 0);

    // Rejected program compilation returns false instead of throwing.
    const glErr = await scheduleDeferredHousePrewarm({
      backend: "webgl2",
      programs: {},
      ensureProgramAsync: async () => {
        throw new Error("compile failed");
      },
    });
    assert.equal(glErr, false);
  });
});

describe("createHouseBootTimer", () => {
  // Records rounded performance marks and measures and stays fault-tolerant when performance APIs are absent or throw.
  it("records rounded phase measures and survives missing or throwing performance APIs", () => {
    const { perf, marks, measures } = makeFakePerf();
    const timer = createHouseBootTimer(perf);
    assert.equal(timer.mark("a-start"), true);
    assert.equal(timer.mark("a-end"), true);
    const ms = timer.measure("a", "a-start", "a-end");
    assert.equal(ms, 12.35);
    assert.equal(timer.timings.a, 12.35);
    assert.deepEqual(marks, ["a-start", "a-end"]);
    assert.deepEqual(measures, [["a", "a-start", "a-end"]]);

    const empty = createHouseBootTimer(null);
    assert.equal(empty.mark("x"), false);
    assert.equal(empty.measure("x", "a", "b"), null);
    assert.deepEqual(empty.timings, {});

    const throwing = createHouseBootTimer({
      mark() {
        throw new Error("nope");
      },
      measure() {
        throw new Error("nope");
      },
    });
    assert.equal(throwing.mark("x"), false);
    assert.equal(throwing.measure("x", "a", "b"), null);
  });
});

describe("loadHouseBootResources", () => {
  // Loads WASM bridge, scoped executor, and scanned models in parallel, resolves tier, and overlaps GI engine compilation.
  it("loads house boot resources in parallel and overlaps WebGPU GI engine compile", async () => {
    const { perf } = makeFakePerf();
    const timer = createHouseBootTimer(perf);
    let giEngineStarted = false;
    let passedExecOpts = null;
    class FakeHouse {}
    const fakeExec = {
      backend: "webgpu",
      isSoftware: false,
      uploadTraceScene() {},
      ensureGiEngine: async () => {
        giEngineStarted = true;
        return { ready: true };
      },
    };
    const res = await loadHouseBootResources({
      canvas: {},
      timer,
      loc: { search: "", hash: "" },
      doc: makeDoc(),
      baseUrl: "http://localhost/site/demos/house/startup.js",
      loadHouseImpl: async () => ({ House: FakeHouse }),
      pickExecutorImpl: async (_canvas, opts) => {
        passedExecOpts = opts;
        return fakeExec;
      },
      fetchScannedModelsImpl: async () => [["ceramic_vase", new Uint8Array(4)]],
      resolveDeviceTierImpl: async () => ({ tier: "desktop", settings: { minScale: 0.75, maxScale: 1 } }),
      yieldImpl: async () => {},
    });

    assert.equal(res.House, FakeHouse);
    assert.equal(res.exec, fakeExec);
    assert.equal(res.scannedModels.length, 1);
    assert.equal(res.tierInfo.tier, "desktop");
    assert.equal(passedExecOpts.wgslShaderNames, HOUSE_WGSL_SHADERS);
    assert.equal(giEngineStarted, true);
    assert.ok(res.giEnginePromise instanceof Promise);
    assert.deepEqual(await res.giEnginePromise, { ready: true });
    assert.ok("house:bridge" in timer.timings);
    assert.ok("house:executor" in timer.timings);
    assert.ok("house:models" in timer.timings);
    assert.ok("house:parallel-load" in timer.timings);
    assert.ok("house:tier" in timer.timings);
  });

  // Skips starting GI engine compilation when WebGL2 backend is active or #gi=probes disables RT GI.
  it("skips GI engine compile on WebGL2 or when gi probes override is set", async () => {
    let called = false;
    const res = await loadHouseBootResources({
      canvas: {},
      loc: { search: "", hash: "#gi=probes" },
      doc: makeDoc(),
      baseUrl: "http://localhost/site/demos/house/startup.js",
      loadHouseImpl: async () => ({ House: class {} }),
      pickExecutorImpl: async () => ({
        backend: "webgpu",
        uploadTraceScene() {},
        ensureGiEngine: async () => {
          called = true;
        },
      }),
      fetchScannedModelsImpl: async () => [],
      resolveDeviceTierImpl: async () => ({ tier: "desktop", settings: { minScale: 0.75, maxScale: 1 } }),
      yieldImpl: async () => {},
    });
    assert.equal(called, false);
    assert.equal(res.giEnginePromise, null);

    const glRes = await loadHouseBootResources({
      canvas: {},
      loc: { search: "", hash: "" },
      doc: makeDoc(),
      baseUrl: "http://localhost/site/demos/house/startup.js",
      loadHouseImpl: async () => ({ House: class {} }),
      pickExecutorImpl: async () => ({
        backend: "webgl2",
        ensureGiEngine: async () => {
          called = true;
        },
      }),
      fetchScannedModelsImpl: async () => [],
      resolveDeviceTierImpl: async () => ({ tier: "desktop", settings: { minScale: 0.75, maxScale: 1 } }),
      yieldImpl: async () => {},
    });
    assert.equal(called, false);
    assert.equal(glRes.giEnginePromise, null);
  });
});

describe("createHouseGiSettleController", () => {
  // Cancels an active progressive settle handle on motion or restart so two loops never stack.
  it("cancels active progressive settle on motion and never stacks two loops", async () => {
    const doc = makeDoc();
    const { perf } = makeFakePerf();
    const timer = createHouseBootTimer(perf);
    const handles = [];
    const ctrl = createHouseGiSettleController({
      exec: { isRtGiFrameActive: () => true },
      draw: async () => {},
      loc: { hash: "", search: "" },
      doc,
      timer,
      settleRtGiProgressive: (_exec, _draw, opts) => {
        let active = true;
        const h = {
          cancelled: false,
          isActive: () => active,
          cancel() {
            this.cancelled = true;
            active = false;
          },
          finish() {
            active = false;
            opts.onDone?.({ cancelled: false, frames: 12 });
          },
        };
        handles.push(h);
        return h;
      },
    });

    await ctrl.start();
    assert.equal(handles.length, 1);
    assert.equal(ctrl.isActive(), true);
    assert.equal(doc.body.dataset.giSettled, "settling");

    // Starting a second settle cancels the first before creating a replacement.
    await ctrl.start();
    assert.equal(handles[0].cancelled, true);
    assert.equal(handles.length, 2);
    assert.equal(ctrl.isActive(), true);

    // Motion cancel marks dataset state cancelled and clears active handle.
    ctrl.cancel();
    assert.equal(handles[1].cancelled, true);
    assert.equal(ctrl.isActive(), false);
    assert.equal(doc.body.dataset.giSettled, "cancelled");

    // Completing a fresh run marks giSettled true and records house:gi-settle timing.
    await ctrl.start();
    handles[2].finish();
    assert.equal(ctrl.isActive(), false);
    assert.equal(doc.body.dataset.giSettled, "true");
    assert.ok("house:gi-settle" in timer.timings);
  });

  // Uses blocking settleDemoRtGi when #giFrames=N is present in the URL.
  it("runs blocking settle when giFrames hash override is requested", async () => {
    const doc = makeDoc();
    let blockingCalls = 0;
    let progressiveCalls = 0;
    const ctrl = createHouseGiSettleController({
      exec: { isRtGiFrameActive: () => true },
      draw: async () => {},
      loc: { hash: "#giFrames=6", search: "" },
      doc,
      settleRtGi: async () => {
        blockingCalls += 1;
      },
      settleRtGiProgressive: () => {
        progressiveCalls += 1;
        return null;
      },
    });

    const handle = await ctrl.start();
    assert.equal(handle, null);
    assert.equal(blockingCalls, 1);
    assert.equal(progressiveCalls, 0);
    assert.equal(doc.body.dataset.giSettled, "true");
  });
});

describe("finishInitialHouseBoot", () => {
  // Sets document.body.dataset.ready immediately after the first draw before progressive RT GI settles.
  it("signals ready before progressive GI settle resolves and runs deferred prewarm", async () => {
    const doc = makeDoc();
    const win = {};
    const { perf } = makeFakePerf();
    const timer = createHouseBootTimer(perf);
    timer.mark("house:boot-start");
    const order = [];
    let finishSettle = null;
    const giSettle = createHouseGiSettleController({
      exec: { isRtGiFrameActive: () => true },
      draw: async () => {},
      loc: { hash: "", search: "" },
      doc,
      timer,
      settleRtGiProgressive: (_exec, _draw, opts) => {
        order.push(`settle-start:ready=${doc.body.dataset.ready}`);
        let active = true;
        finishSettle = () => {
          active = false;
          order.push("settle-done");
          opts.onDone?.({ cancelled: false, frames: 12 });
        };
        return { isActive: () => active, cancel: () => { active = false; } };
      },
    });

    const handle = await finishInitialHouseBoot({
      doc,
      win,
      exec: {
        backend: "webgpu",
        waitForPrewarm: async () => { order.push("prewarm-wait"); },
      },
      view: { id: "house-view" },
      draw: async () => { order.push("first-draw"); },
      kickExposureLoop: () => { order.push("exposure"); },
      surfaces: { start: () => { order.push("surfaces"); } },
      giSettle,
      giEnginePromise: Promise.resolve().then(() => { order.push("gi-engine"); }),
      loc: { hash: "", search: "" },
      timer,
      syncRtGi: async () => { order.push("sync-rt-gi"); },
      scheduleDeferredPrewarmFn: async () => {
        order.push("deferred-prewarm");
        return true;
      },
    });

    // Ready is true BEFORE progressive settle finishes.
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(doc.body.dataset.giSettled, "settling");
    assert.ok(handle.isActive());
    assert.equal(win.__houseBootTimings, timer.timings);
    assert.ok("house:first-draw" in timer.timings);
    assert.ok("house:boot-total" in timer.timings);
    assert.deepEqual(order.slice(0, 7), [
      "gi-engine",
      "sync-rt-gi",
      "prewarm-wait",
      "first-draw",
      "exposure",
      "surfaces",
      "settle-start:ready=true",
    ]);

    finishSettle();
    assert.equal(doc.body.dataset.giSettled, "true");
  });

  // Waits for blocking settle to complete before setting dataset.ready when #giFrames=N is specified.
  it("blocks ready until settle finishes when giFrames override is set", async () => {
    const doc = makeDoc();
    let readyAtSettleStart = null;
    let drewBeforeSettle = false;
    let exposureKicked = false;
    let surfacesStarted = false;
    let resolveBlocking = null;
    const giSettle = createHouseGiSettleController({
      exec: { isRtGiFrameActive: () => true },
      draw: async () => {},
      loc: { hash: "#giFrames=4", search: "" },
      doc,
      settleRtGi: () =>
        new Promise((resolve) => {
          readyAtSettleStart = doc.body.dataset.ready ?? "unset";
          resolveBlocking = resolve;
        }),
    });

    const bootPromise = finishInitialHouseBoot({
      doc,
      win: {},
      exec: { backend: "webgpu" },
      draw: async () => { drewBeforeSettle = true; },
      kickExposureLoop: () => { exposureKicked = true; },
      surfaces: { start: () => { surfacesStarted = true; } },
      giSettle,
      loc: { hash: "#giFrames=4", search: "" },
      scheduleDeferredPrewarmFn: async () => false,
    });

    await new Promise((r) => setTimeout(r, 0));
    assert.equal(drewBeforeSettle, true);
    assert.equal(readyAtSettleStart, "unset");
    assert.equal(doc.body.dataset.ready, undefined);
    assert.equal(exposureKicked, false);
    assert.equal(surfacesStarted, false);

    resolveBlocking();
    const handle = await bootPromise;
    assert.equal(handle, null);
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(doc.body.dataset.giSettled, "true");
    assert.equal(exposureKicked, true);
    assert.equal(surfacesStarted, true);
  });
});
