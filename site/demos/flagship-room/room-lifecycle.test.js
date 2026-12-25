import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  FLAGSHIP_MODEL_IDS,
  createFlagshipRebuilder,
  initializeFlagshipSession,
  installFlagshipModels,
  syncFlagshipBakedState,
  syncFlagshipCaustics,
  wantBakeForState,
  wantCausticsForState,
  yieldTask,
} from "./room-lifecycle.js";

function makeModelReceiver() {
  const loaded = [];
  return {
    loaded,
    loadModel(id, bytes) {
      loaded.push([id, bytes.byteLength]);
    },
  };
}

function makeCallLog() {
  const entries = [];
  return {
    record(item) {
      entries.push(item);
    },
    clear() {
      entries.length = 0;
    },
    all() {
      return [...entries];
    },
  };
}

function makeFallbackFlagshipFactory() {
  const calls = [];
  class FakeFlagship {
    constructor(opts) {
      this.probes = opts.probes;
      this.models = [];
      this.scale = null;
      this.detail = null;
      calls.push(["ctor", opts.probes]);
    }
    loadModel(id) { this.models.push(id); calls.push(["model", id]); }
    setRenderScale(s) { this.scale = s; calls.push(["scale", s]); }
    setSurfaceDetail(en) { this.detail = en; calls.push(["detail", en]); }
    setBakeEnabled() {}
    setLightScales() {}
    setCarriedBox() {}
    meshes() { return [{ id: 0 }]; }
    textures() { return [{ id: 0 }]; }
  }
  return { FakeFlagship, calls };
}

function makeRebuilderHarness() {
  const rec = { events: [], state: { mode: "room", preset: "noon", seed: 101, baked: false, lamp: 1, lampOnly: false } };
  rec.view = {
    isWorker: true,
    async rebuild(args) {
      rec.events.push(["workerRebuild", args.presetOnly, args.probes, args.traceMode]);
      return { meshes: [], textures: args.presetOnly ? null : [], tracePack: new Uint8Array(80) };
    },
  };
  const fakeDoc = { getElementById: () => null, querySelectorAll: () => [] };
  const exec = { backend: "webgpu", uploadTraceScene: async () => {} };
  const surfaces = {
    cancel: () => rec.events.push("surfacesCancel"),
    start: () => rec.events.push("surfacesStart"),
    isDetailEnabled: () => true,
    getOptions: () => ({ textures: "scanned" }),
  };
  const rebuild = createFlagshipRebuilder({
    doc: fakeDoc,
    exec,
    Flagship: class MainFlagship {
      constructor(opts) { this.probes = opts.probes; rec.events.push(["mainCtor", opts.probes]); }
      setPreset(p) { rec.events.push(["mainPreset", p]); }
      setSurfaceDetail() {}
      loadModel() {}
      meshes() { return []; }
      textures() { return []; }
      free() { rec.events.push("mainFree"); }
    },
    scannedModels: [],
    getState: () => rec.state,
    setState: (s) => { rec.state = s; },
    getView: () => rec.view,
    setView: (v) => { rec.view = v; },
    surfaces,
    photo: { stop: () => {} },
    loop: { setAdapting: (v) => rec.events.push(["adapting", v]) },
    syncBaked: async () => { rec.events.push("syncBaked"); },
    draw: async () => { rec.events.push("draw"); },
    replaceHash: () => {},
    loc: { search: "", hash: "" },
    baseUrl: "http://127.0.0.1/demos/flagship-room/demo.js",
    uploadAssetsImpl: async () => {},
    syncDemoRtGiImpl: async (_e, _v, mode) => { rec.events.push(["syncGi", mode]); },
    settleDemoRtGiImpl: async () => 0,
    yieldImpl: async () => {},
  });
  return { rec, rebuild };
}

describe("room-lifecycle pure helpers", () => {
  // Reports true for wantBakeForState only in baked room noon or lamplight presets.
  it("evaluates wantBakeForState across modes presets and baked flags", () => {
    assert.equal(FLAGSHIP_MODEL_IDS.length, 4);
    assert.equal(wantBakeForState({ mode: "room", baked: true, preset: "noon" }), true);
    assert.equal(wantBakeForState({ mode: "room", baked: true, preset: "lamplight" }), true);
    assert.equal(wantBakeForState({ mode: "room", baked: true, preset: "golden" }), false);
    assert.equal(wantBakeForState({ mode: "room", baked: false, preset: "noon" }), false);
    assert.equal(wantBakeForState({ mode: "seeds", baked: true, preset: "noon" }), false);
  });

  // Installs scanned models only in room mode and yields cleanly via yieldTask.
  it("installs scanned models only in room mode and resolves yieldTask", async () => {
    const view = makeModelReceiver();
    const models = [["ceramic_vase", new Uint8Array(4)], ["brass_vase", new Uint8Array(8)]];
    installFlagshipModels(view, { mode: "seeds" }, models);
    assert.equal(view.loaded.length, 0);
    installFlagshipModels(view, { mode: "room" }, models);
    assert.deepEqual(view.loaded, [["ceramic_vase", 4], ["brass_vase", 8]]);
    assert.equal(await yieldTask(), undefined);
  });

  // Syncs baked lightmaps for both worker clients (fetching bytes only when baked is wanted) and main-thread views.
  it("syncs baked lightmap state across worker and main thread flagship views", async () => {
    const workerCalls = makeCallLog();
    const workerView = {
      isWorker: true,
      async setBaked(state, bytes) {
        workerCalls.record([state.baked, bytes ? bytes.byteLength : null]);
      },
    };
    await syncFlagshipBakedState(
      workerView,
      { mode: "room", baked: true, preset: "noon" },
      { fetchBakeBytesImpl: async () => new Uint8Array(12) },
    );
    await syncFlagshipBakedState(
      workerView,
      { mode: "room", baked: false, preset: "noon" },
      { fetchBakeBytesImpl: async () => { throw new Error("should not fetch"); } },
    );
    assert.deepEqual(workerCalls.all(), [[true, 12], [false, null]]);

    let mainSynced = 0;
    await syncFlagshipBakedState(
      { isWorker: false },
      { mode: "room", baked: true, preset: "noon" },
      { syncBakedStateImpl: async () => { mainSynced += 1; } },
    );
    assert.equal(mainSynced, 1);
  });
});

describe("initializeFlagshipSession", () => {
  // Uses worker client with lazy probes and parallel GI engine init on WebGPU.
  it("initializes worker session with lazy probes and parallel GI compile on WebGPU", async () => {
    const tracePack = new Uint8Array(96);
    const stages = makeCallLog();
    let waitedForPrewarm = 0;
    const exec = {
      backend: "webgpu",
      giCompiled: false,
      prewarmSettled: false,
      uploadTraceScene: async () => {},
      ensureGiEngine: async () => { exec.giCompiled = true; },
      waitForPrewarm: async () => {
        waitedForPrewarm += 1;
        exec.prewarmSettled = true;
      },
    };
    const fakeWorkerClient = {
      isWorker: true,
      initArgs: null,
      async init(args) {
        this.initArgs = args;
        return {
          preset: args.state.preset,
          meshes: [{ id: 0 }],
          textures: [{ id: 1 }],
          tracePack,
        };
      },
    };
    let syncedTrace = null;
    const res = await initializeFlagshipSession({
      canvas: {},
      wasmUrl: "http://127.0.0.1/pkg/render.wasm",
      initialSurface: { textures: "scanned" },
      loc: { hash: "", search: "" },
      baseUrl: "http://127.0.0.1/demos/flagship-room/demo.js",
      pickExecutorImpl: async () => exec,
      fetchScannedModelsImpl: async () => [["ceramic_vase", new Uint8Array(4)]],
      createWorkerClientImpl: () => fakeWorkerClient,
      shouldUseWorkerImpl: () => true,
      uploadAssetsImpl: async () => {},
      syncDemoRtGiImpl: async (_e, _v, mode, opts) => { syncedTrace = { mode, bytes: opts.traceBytes }; },
      yieldImpl: async () => {},
      onStage: (stage) => stages.record(stage),
    });
    assert.equal(res.view, fakeWorkerClient);
    assert.equal(res.Flagship, null);
    assert.equal(exec.giCompiled, true);
    assert.equal(waitedForPrewarm, 1);
    assert.deepEqual(stages.all(), ["downloading", "building", "compiling"]);
    assert.equal(fakeWorkerClient.initArgs.probes, "lazy");
    assert.equal(fakeWorkerClient.initArgs.wantTracePack, true);
    assert.equal(syncedTrace.mode, "full");
    assert.equal(syncedTrace.bytes, tracePack);
  });

  // Falls back cleanly to main-thread Flagship with eager probes on WebGL2 when worker is disabled or throws.
  it("falls back to main-thread Flagship construction when worker is disabled or fails", async () => {
    const factory = makeFallbackFlagshipFactory();
    const res = await initializeFlagshipSession({
      canvas: {},
      wasmUrl: "http://127.0.0.1/pkg/render.wasm",
      initialSurface: { textures: "legacy" },
      loc: { hash: "#scale=0.67", search: "?worker=0" },
      baseUrl: "http://127.0.0.1/demos/flagship-room/demo.js",
      loadRenderImpl: async () => ({ Flagship: factory.FakeFlagship }),
      pickExecutorImpl: async () => ({ backend: "webgl2" }),
      fetchScannedModelsImpl: async () => [["alarm_clock", new Uint8Array(2)]],
      createWorkerClientImpl: () => { throw new Error("Worker unsupported"); },
      shouldUseWorkerImpl: () => true,
      syncBakedStateImpl: async () => { factory.calls.push("syncBaked"); },
      uploadAssetsImpl: async () => { factory.calls.push("upload"); },
      syncDemoRtGiImpl: async () => { factory.calls.push("syncGi"); },
      yieldImpl: async () => {},
    });
    assert.ok(res.view instanceof factory.FakeFlagship);
    assert.equal(res.view.probes, "eager");
    assert.equal(res.view.scale, 0.67);
    assert.equal(res.view.detail, false);
    assert.deepEqual(res.view.models, ["alarm_clock"]);
    assert.deepEqual(factory.calls, [
      ["ctor", "eager"],
      ["model", "alarm_clock"],
      ["scale", 0.67],
      "syncBaked",
      ["detail", false],
      "upload",
      "syncGi",
    ]);
  });
});

describe("createFlagshipRebuilder", () => {
  // Rebuilds preset-only switches via refit without cancelling surfaces, and full mode switches with surface restart.
  it("rebuilds worker and main-thread views for preset-only and full transitions", async () => {
    const { rec, rebuild } = makeRebuilderHarness();

    await rebuild({ preset: "lamplight" });
    assert.equal(rec.state.preset, "lamplight");
    assert.deepEqual(rec.events, [
      ["workerRebuild", true, "lazy", "refit"],
      ["syncGi", "refit"],
      "draw",
      ["adapting", true],
    ]);

    rec.events.length = 0;
    await rebuild({ mode: "seeds" });
    assert.equal(rec.state.mode, "seeds");
    assert.ok(rec.events.includes("surfacesCancel"));
    assert.ok(rec.events.includes("surfacesStart"));
    assert.deepEqual(rec.events.find((e) => Array.isArray(e) && e[0] === "workerRebuild"), [
      "workerRebuild",
      false,
      "lazy",
      "full",
    ]);

    // Main-thread fallback branch exercises presetOnly and full rebuild cleanly.
    rec.events.length = 0;
    rec.state = { mode: "room", preset: "noon", seed: 101, baked: false };
    rec.view = {
      isWorker: false,
      setPreset: (p) => rec.events.push(["mainPreset", p]),
      meshes: () => [],
      textures: () => [],
      free: () => rec.events.push("mainFree"),
    };
    await rebuild({ preset: "golden" });
    assert.equal(rec.state.preset, "golden");
    assert.ok(rec.events.some((e) => Array.isArray(e) && e[0] === "mainPreset" && e[1] === "golden"));

    rec.events.length = 0;
    await rebuild({ seed: 202 });
    assert.equal(rec.state.seed, 202);
    assert.equal(rec.view.probes, "lazy");
    assert.ok(rec.events.includes("mainFree"));
  });

  // Cancels in-flight settle on rebuild, uses progressive settle by default, and blocks when #giFrames is set.
  it("dispatches progressive vs blocking GI settle and cancels prior handle on rebuild", async () => {
    const events = makeCallLog();
    let state = { mode: "room", preset: "noon", seed: 101, baked: false, lamp: 1, lampOnly: false };
    const view = {
      isWorker: true,
      async rebuild() {
        return { meshes: [], textures: null, tracePack: new Uint8Array(80) };
      },
    };
    const fakeHandle = { cancel() {}, isActive: () => true, promise: Promise.resolve() };
    const baseOpts = {
      doc: { getElementById: () => null, querySelectorAll: () => [] },
      exec: { backend: "webgpu", uploadTraceScene: async () => {} },
      Flagship: null,
      scannedModels: [],
      getState: () => state,
      setState: (s) => { state = s; },
      getView: () => view,
      setView: () => {},
      surfaces: { cancel() {}, start() {}, isDetailEnabled: () => true, getOptions: () => ({ textures: "scanned" }) },
      photo: { stop() {} },
      loop: { setAdapting() {} },
      syncBaked: async () => {},
      draw: async () => { events.record("draw"); },
      settleStep: async () => { events.record("settleStep"); },
      replaceHash: () => {},
      cancelSettle: () => { events.record("cancelSettle"); },
      onSettleHandle: (h) => { events.record(["handle", h === fakeHandle]); },
      onStage: (s, d) => { events.record(["stage", s, d ?? null]); },
      uploadAssetsImpl: async () => {},
      syncDemoRtGiImpl: async () => {},
      settleDemoRtGiImpl: async () => { events.record("blockingSettle"); return 4; },
      settleDemoRtGiProgressiveImpl: (_e, _s, opts) => {
        events.record("progressiveSettle");
        opts.onProgress({ completed: 2, total: 12 });
        opts.onDone({ ran: 1, total: 12, cancelled: false });
        return fakeHandle;
      },
      yieldImpl: async () => {},
    };

    const progressiveRebuild = createFlagshipRebuilder({ ...baseOpts, loc: { search: "", hash: "" } });
    await progressiveRebuild({ preset: "golden" });
    const progEvents = events.all();
    assert.ok(progEvents.includes("cancelSettle"));
    assert.ok(progEvents.includes("progressiveSettle"));
    assert.ok(!progEvents.includes("blockingSettle"));
    assert.ok(progEvents.some((e) => Array.isArray(e) && e[0] === "handle" && e[1] === true));

    events.clear();
    const blockingRebuild = createFlagshipRebuilder({ ...baseOpts, loc: { search: "", hash: "#giFrames=12" } });
    await blockingRebuild({ preset: "noon" });
    const blockEvents = events.all();
    assert.ok(blockEvents.includes("cancelSettle"));
    assert.ok(blockEvents.includes("blockingSettle"));
    assert.ok(!blockEvents.includes("progressiveSettle"));
  });

  // Enables caustics for room sun/moon presets and syncs both WebGPU and WebGL2 executors.
  it("checks wantCausticsForState and syncs WebGPU and WebGL2 caustic paths", async () => {
    assert.equal(wantCausticsForState({ mode: "room", preset: "noon" }), true);
    assert.equal(wantCausticsForState({ mode: "room", preset: "golden" }), true);
    assert.equal(wantCausticsForState({ mode: "room", preset: "moonlight" }), true);
    assert.equal(wantCausticsForState({ mode: "room", preset: "lamplight" }), false);
    assert.equal(wantCausticsForState({ mode: "seeds", preset: "noon" }), false);

    let uploadedTrace = null;
    const wgpuExec = {
      backend: "webgpu",
      ensureCausticEngine: async () => ({
        hasScene: false,
        uploadTraceScene: (bytes) => { uploadedTrace = bytes; },
      }),
    };
    const traceBytes = new Uint8Array([1, 2, 3]);
    await syncFlagshipCaustics(wgpuExec, { packTraceScene: () => traceBytes }, { mode: "room", preset: "noon" }, { doc: null });
    assert.equal(uploadedTrace, traceBytes);
    assert.equal(wgpuExec._causticBound, true);

    await syncFlagshipCaustics(wgpuExec, {}, { mode: "room", preset: "lamplight" }, { doc: null });
    assert.equal(wgpuExec._causticBound, false);

    let uploadedCpu = null;
    const glExec = {
      backend: "webgl2",
      uploadCausticMap: (w, h, floats) => { uploadedCpu = { w, h, len: floats.length }; },
    };
    await syncFlagshipCaustics(
      glExec,
      { causticMapCpu: async (res) => ({ width: res, height: res, floats: new Float32Array(res * res * 4) }) },
      { mode: "room", preset: "golden" },
      { doc: null },
    );
    assert.deepEqual(uploadedCpu, { w: 256, h: 256, len: 256 * 256 * 4 });
    assert.equal(glExec._causticRebuildCount, 1);
  });
});
