import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { collectRoomTransfers, createRoomWorkerHandler } from "./room-worker.js";
import {
  createWorkerFlagshipClient,
  packScannedModelsForTransfer,
  shouldUseFlagshipWorker,
} from "./room-worker-client.js";

function makeFakeFlagshipClass(log) {
  return class FakeFlagship {
    constructor(opts) {
      this.opts = opts;
      this.preset = opts.preset ?? "noon";
      this.probesBaked = opts.probes !== "lazy";
      this.freed = false;
      this.ev100 = 8.0;
      log.push(["construct", opts]);
    }
    loadModel(id, bytes) { log.push(["loadModel", id, bytes.byteLength]); }
    setRenderScale(s) { log.push(["setRenderScale", s]); }
    step(f, s, dt) { log.push(["step", f, s, dt]); }
    look(y, p) { log.push(["look", y, p]); }
    stepExposure(dt) { this.ev100 -= dt; log.push(["stepExposure", dt]); }
    setPreset(p) { this.preset = p; log.push(["setPreset", p]); }
    loadBake(b) { log.push(["loadBake", b.byteLength]); }
    setBakeEnabled(en) { log.push(["setBakeEnabled", en]); }
    setLightScales(...args) { log.push(["setLightScales", ...args]); }
    setCarriedBox(t) { log.push(["setCarriedBox", t]); }
    setEv100(ev) { this.ev100 = ev; log.push(["setEv100", ev]); }
    setSurfaceDetail(en) { log.push(["setSurfaceDetail", en]); }
    reportFrameMs(ms) { log.push(["reportFrameMs", ms]); }
    bakeProbes() { this.probesBaked = true; log.push(["bakeProbes"]); }
    reset() { log.push(["reset"]); }
    meshes() {
      return [{ id: 0, vertices: new Float32Array([1, 2, 3]), indices: new Uint32Array([0, 1, 2]), surface: null, lightmapUvs: null }];
    }
    textures() {
      return [{ id: 0, width: 1, height: 1, pixels: new Uint8Array([9, 8, 7, 255]), srgb: true }];
    }
    textureBindings() { return [{ albedo: 0, scanned: "plaster" }]; }
    packTraceScene() { log.push(["packTraceScene"]); return new Uint8Array(96); }
    refitTraceScene() { log.push(["refitTraceScene"]); return new Uint8Array(84); }
    traceCamera(w, h) { log.push(["traceCamera", w, h]); return new Float32Array(28); }
    frame(w, h) { log.push(["frame", w, h]); return new Uint32Array([1, 2, 3]); }
    readouts() { return { preset: this.preset, ev100: this.ev100, probesBaked: this.probesBaked }; }
    photoBegin(w, h) { log.push(["photoBegin", w, h]); }
    photoStep(ms) { log.push(["photoStep", ms]); return 4; }
    photoProgress() { return 0.5; }
    photoPixels() { return new Uint8ClampedArray([10, 20, 30, 255]); }
    free() { this.freed = true; log.push(["free"]); }
  };
}

function makeInMemoryWorker(handler) {
  const listeners = { message: [], error: [] };
  let queue = Promise.resolve();
  let terminated = false;
  return {
    get terminated() { return terminated; },
    addEventListener(type, fn) { listeners[type].push(fn); },
    emitError(err) { for (const fn of listeners.error) fn(err); },
    postMessage(msg) {
      queue = queue.then(async () => {
        try {
          const result = await handler(msg);
          if (msg.id != null) {
            collectRoomTransfers(result);
            for (const fn of listeners.message) fn({ data: { id: msg.id, ok: true, result } });
          }
        } catch (err) {
          if (msg.id != null) {
            for (const fn of listeners.message) {
              fn({ data: { id: msg.id, ok: false, error: String(err?.message || err) } });
            }
          }
        }
      });
    },
    terminate() { terminated = true; },
  };
}

describe("shouldUseFlagshipWorker", () => {
  // Defaults to true when Worker is available and false when unavailable.
  it("defaults based on Worker availability", () => {
    assert.equal(shouldUseFlagshipWorker("", "", { workerCtor: function FakeWorker() {} }), true);
    assert.equal(shouldUseFlagshipWorker("", "", { workerCtor: undefined }), false);
  });

  // Honors worker=0 and worker=false in query or hash and lets hash override query.
  it("honors worker query and hash overrides cleanly", () => {
    const opts = { workerCtor: function FakeWorker() {} };
    assert.equal(shouldUseFlagshipWorker("?worker=0", "", opts), false);
    assert.equal(shouldUseFlagshipWorker("?worker=false", "", opts), false);
    assert.equal(shouldUseFlagshipWorker("", "#worker=0", opts), false);
    assert.equal(shouldUseFlagshipWorker("?worker=0", "#worker=1", opts), true);
    assert.equal(shouldUseFlagshipWorker("?worker=1", "#worker=false", opts), false);
    assert.equal(shouldUseFlagshipWorker("?worker=1", "", { workerCtor: null }), false);
  });
});

describe("packScannedModelsForTransfer", () => {
  // Normalizes Array, Map, and plain object inputs and copies non-full buffer slices.
  it("packs array map object and subarray entries into transferable buffers", () => {
    const full = new Uint8Array([1, 2, 3, 4]);
    const backing = new Uint8Array([9, 8, 7, 6, 5]);
    const slice = backing.subarray(1, 3);

    const fromArr = packScannedModelsForTransfer([["vase", full], ["clock", slice], ["empty", new Uint8Array(0)]]);
    assert.equal(fromArr.entries.length, 2);
    assert.equal(fromArr.transfer.length, 2);
    assert.equal(fromArr.entries[0][1], full);
    assert.equal(fromArr.transfer[0], full.buffer);
    assert.notEqual(fromArr.transfer[1], backing.buffer);
    assert.deepEqual([...fromArr.entries[1][1]], [8, 7]);

    const fromMap = packScannedModelsForTransfer(new Map([["lantern", full]]));
    assert.equal(fromMap.entries.length, 1);

    const fromObj = packScannedModelsForTransfer({ ceramic_vase: full });
    assert.equal(fromObj.entries[0][0], "ceramic_vase");

    assert.deepEqual(packScannedModelsForTransfer(null), { entries: [], transfer: [] });
  });
});

describe("collectRoomTransfers", () => {
  // Collects unique ArrayBuffers across meshes, textures, trace packs, commands, and photo outputs.
  it("collects unique non-empty transferable buffers from worker payloads", () => {
    const shared = new Float32Array([1, 2, 3]);
    const idx = new Uint32Array([0, 1, 2]);
    const lm = new Float32Array([0, 0]);
    const pix = new Uint8Array([255, 0, 0, 255]);
    const tracePack = new Uint8Array(16);
    const commands = new Uint32Array(4);
    const bytes = new Uint8Array(8);
    const floats = new Float32Array(4);
    const pixels = new Uint8ClampedArray(4);

    const out = collectRoomTransfers({
      meshes: [{ vertices: shared, indices: idx, surface: shared, lightmapUvs: lm }],
      textures: [{ pixels: pix }],
      tracePack,
      commands,
      bytes,
      floats,
      pixels,
    });
    assert.equal(out.length, 9);
    assert.ok(out.includes(shared.buffer));
    assert.ok(out.includes(tracePack.buffer));
    assert.ok(out.includes(commands.buffer));
    assert.ok(out.includes(pixels.buffer));
    assert.deepEqual(collectRoomTransfers(null), []);
    assert.deepEqual(collectRoomTransfers({ bytes: new Uint8Array(0) }), []);
  });
});

describe("createRoomWorkerHandler", () => {
  // Rejects view ops before init and unknown ops after init, and caches render module loads.
  it("validates lifecycle ordering and caches WASM module loading", async () => {
    const log = [];
    let loads = 0;
    const FakeFlagship = makeFakeFlagshipClass(log);
    const handle = createRoomWorkerHandler({
      loadRenderImpl: async (url, opts) => {
        loads += 1;
        return { Flagship: FakeFlagship, url, opts };
      },
      nowMs: () => 10,
    });

    await assert.rejects(() => handle({ op: "frame", width: 64, height: 40 }), /not initialized/);
    assert.deepEqual(await handle({ op: "preload", wasmUrl: "/render.wasm", simd: true }), { ready: true });
    assert.deepEqual(await handle({ op: "preload", wasmUrl: "/render.wasm", simd: true }), { ready: true });
    assert.equal(loads, 1);

    const initRes = await handle({
      op: "init",
      wasmUrl: "/render.wasm",
      simd: true,
      state: { mode: "room", preset: "noon", baked: false, t: 0, adapt: 0, carry: 0 },
      probes: "lazy",
      scannedModels: [["ceramic_vase", new Uint8Array([1, 2, 3]).buffer]],
      lockedScale: 0.75,
      pose: { fwd: 0, str: 0, yaw: 10, pitch: 0 },
      surfaceDetail: true,
      wantTracePack: true,
    });
    assert.equal(loads, 1);
    assert.equal(initRes.meshes.length, 1);
    assert.equal(initRes.textures.length, 1);
    assert.equal(initRes.tracePack.byteLength, 96);
    assert.equal(initRes.readouts.probesBaked, false);
    assert.ok(log.some(([op, id]) => op === "loadModel" && id === "ceramic_vase"));
    assert.ok(log.some(([op, s]) => op === "setRenderScale" && s === 0.75));

    const bakedRes = await handle({ op: "bakeProbes" });
    assert.equal(bakedRes.readouts.probesBaked, true);

    const presetRes = await handle({
      op: "rebuild",
      state: { mode: "room", preset: "lamplight", baked: true, lamp: 0.5, carry: 0.2 },
      presetOnly: true,
      bakeBytes: new Uint8Array([1, 2, 3, 4]),
      wantTracePack: true,
      traceMode: "refit",
    });
    assert.equal(presetRes.textures, null);
    assert.equal(presetRes.tracePack.byteLength, 84);
    assert.ok(log.some(([op, p]) => op === "setPreset" && p === "lamplight"));
    assert.ok(log.some(([op, len]) => op === "loadBake" && len === 4));

    const fullRebuild = await handle({
      op: "rebuild",
      state: { mode: "seeds", preset: "noon", baked: false },
      probes: "lazy",
      presetOnly: false,
      wantTracePack: false,
    });
    assert.equal(fullRebuild.textures.length, 1);
    assert.equal(fullRebuild.tracePack, null);

    await assert.rejects(() => handle({ op: "bogusOp" }), /Unknown flagship room worker op/);
    await handle({ op: "free" });
    await assert.rejects(() => handle({ op: "meshes" }), /not initialized/);
  });
});

describe("createWorkerFlagshipClient", () => {
  // Bridges all async and fire-and-forget view methods cleanly across the worker RPC channel.
  it("proxies full flagship view lifecycle and rejects cleanly on worker error or free", async () => {
    const log = [];
    const FakeFlagship = makeFakeFlagshipClass(log);
    let tick = 100;
    const handler = createRoomWorkerHandler({
      loadRenderImpl: async () => ({ Flagship: FakeFlagship }),
      nowMs: () => {
        tick += 2;
        return tick;
      },
    });
    const fakeWorker = makeInMemoryWorker(handler);
    const client = createWorkerFlagshipClient({
      wasmUrl: "http://127.0.0.1/pkg/render.wasm",
      simd: false,
      worker: fakeWorker,
    });
    assert.equal(client.isWorker, true);

    const initRes = await client.init({
      state: { mode: "room", preset: "noon", baked: false, t: 0, adapt: 0 },
      probes: "lazy",
      scannedModels: [["brass_vase", new Uint8Array([5, 6])]],
      wantTracePack: true,
    });
    assert.equal(initRes.tracePack.byteLength, 96);
    assert.equal(client.readouts().preset, "noon");
    assert.equal(client.textureBindings()[0].scanned, "plaster");

    await client.bakeProbes();
    assert.equal(client.readouts().probesBaked, true);

    const cmds = await client.frame(320, 200);
    assert.deepEqual([...cmds], [1, 2, 3]);
    assert.equal((await client.meshes()).length, 1);
    assert.equal((await client.textures()).length, 1);
    await client.setBaked({ mode: "room", preset: "noon", baked: true }, new Uint8Array([7, 8]));
    await client.reset({ mode: "room", preset: "noon", baked: false });
    await client.stepExposure(0.25);
    assert.equal(client.readouts().ev100, 7.75);

    client.step(1, 0, 0.05);
    client.look(0.1, -0.05);
    client.reportFrameMs(8.5);
    client.setSurfaceDetail(false);
    client.setLightScales(1, 0.5, 1, 1, 1);
    client.setCarriedBox(0.4);
    client.setEv100(3.2);
    client.loadBake(new Uint8Array([4, 5]));
    client.setBakeEnabled(false);
    assert.equal((await client.packTraceScene()).byteLength, 96);
    assert.equal((await client.refitTraceScene()).byteLength, 84);
    assert.equal((await client.traceCamera(64, 40)).length, 28);

    client.photoBegin(64, 40);
    assert.equal(await client.photoStep(10), 4);
    assert.equal(await client.photoProgress(), 0.5);
    assert.deepEqual([...(await client.photoPixels())], [10, 20, 30, 255]);

    const pendingErr = client.meshes();
    fakeWorker.emitError({ message: "worker crashed" });
    await assert.rejects(() => pendingErr, /worker crashed/);

    client.free();
    assert.equal(fakeWorker.terminated, true);
    await assert.rejects(() => client.frame(64, 40), /terminated/);
  });
});
