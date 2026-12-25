// room-worker-client.js — Main-thread client proxy for `room-worker.js` so
// heavy flagship room construction, lazy probe baking, BVH packing, and frame
// encoding stay off the browser main thread.

import { takeEarlyModule } from "../../js/early-start.js";
import { preferSimd } from "../../js/engines/bridge.js";
import { reportBenchWorkerSample } from "../../js/engines/worker-gpu-queue.js";

/**
 * Reports whether the Flagship Period Room should build and run WASM inside
 * `room-worker.js`. Honors `?worker=0|1` and `#worker=0|1`, defaulting to
 * `typeof Worker === "function"`.
 */
export function shouldUseFlagshipWorker(search = "", hash = "", { workerCtor = globalThis.Worker } = {}) {
  const available = typeof workerCtor === "function";
  const merged = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams(String(hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const flag = merged.get("worker");
  if (flag === "0" || flag === "false") return false;
  if (flag === "1" || flag === "true") return available;
  return available;
}

/**
 * Normalizes scanned model entries (`Array`, `Map`, or plain object) into
 * `[id, Uint8Array]` pairs plus a zero-copy transferable `ArrayBuffer[]` list.
 */
export function packScannedModelsForTransfer(scannedModels) {
  const entries = [];
  const transfer = [];
  if (!scannedModels) return { entries, transfer };
  const iter = Array.isArray(scannedModels)
    ? scannedModels
    : scannedModels instanceof Map
      ? scannedModels.entries()
      : Object.entries(scannedModels);
  for (const [id, bytes] of iter) {
    if (!bytes || !bytes.byteLength) continue;
    const copy =
      bytes instanceof Uint8Array && bytes.byteOffset === 0 && bytes.byteLength === bytes.buffer.byteLength
        ? bytes
        : new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength).slice();
    entries.push([id, copy]);
    transfer.push(copy.buffer);
  }
  return { entries, transfer };
}

function attachListeners(worker, onMessage, onError) {
  if (typeof worker.addEventListener === "function") {
    worker.addEventListener("message", onMessage);
    worker.addEventListener("error", onError);
  } else {
    worker.onmessage = onMessage;
    worker.onerror = onError;
  }
}

function createWorkerRpc(worker) {
  let nextId = 1;
  let terminated = false;
  const pending = new Map();

  const rejectAll = (err) => {
    for (const entry of pending.values()) entry.reject(err);
    pending.clear();
  };

  attachListeners(
    worker,
    (ev) => {
      const msg = ev?.data ?? ev;
      if (!msg || typeof msg !== "object" || msg.id == null) return;
      const entry = pending.get(msg.id);
      if (!entry) return;
      pending.delete(msg.id);
      if (msg.ok) entry.resolve(msg.result);
      else entry.reject(new Error(msg.error || "flagship room worker error"));
    },
    (ev) => {
      rejectAll(ev?.error || new Error(ev?.message || "flagship room worker error"));
    },
  );

  function call(op, payload = {}, transfer = []) {
    if (terminated) return Promise.reject(new Error("flagship room worker terminated"));
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      worker.postMessage({ id, op, ...payload }, transfer);
    });
  }

  function post(op, payload = {}, transfer = []) {
    if (terminated) return;
    worker.postMessage({ op, ...payload }, transfer);
  }

  function terminate() {
    if (terminated) return;
    post("free");
    terminated = true;
    rejectAll(new Error("flagship room worker freed"));
    worker.terminate?.();
  }

  return { call, post, terminate };
}

function buildWorkerSceneMethods(rpc, resolvedWasmUrl, simd, cache, getEarlyModule) {
  return {
    async init({
      state,
      probes = "eager",
      scannedModels = null,
      bakeBytes = null,
      tier = null,
      lockedScale = null,
      pose = null,
      surfaceDetail = true,
      wantTracePack = false,
      gpuDriven = false,
    }) {
      const wasmModule = await getEarlyModule();
      const { entries, transfer } = packScannedModelsForTransfer(scannedModels);
      const res = await rpc.call(
        "init",
        {
          wasmUrl: resolvedWasmUrl,
          wasmModule,
          simd,
          state,
          probes,
          scannedModels: entries,
          bakeBytes,
          tier,
          lockedScale,
          pose,
          surfaceDetail,
          wantTracePack,
          gpuDriven,
        },
        transfer,
      );
      cache.readouts = res.readouts;
      cache.textureBindings = res.textureBindings ?? [];
      return res;
    },
    async classifyTier(probeMs, software, maxTextureDim, coarsePointer, physicalPixels) {
      const res = await rpc.call("classifyTier", {
        wasmUrl: resolvedWasmUrl,
        simd,
        probeMs,
        software,
        maxTextureDim,
        coarsePointer,
        physicalPixels,
      });
      return res.code;
    },
    async setTier(tier) {
      const res = await rpc.call("setTier", { tier });
      if (res?.readouts) cache.readouts = res.readouts;
      return res;
    },
    async rebuild({
      state,
      probes = "eager",
      presetOnly = false,
      bakeBytes = null,
      tier = null,
      surfaceDetail = true,
      wantTracePack = false,
      traceMode = "full",
    }) {
      const wasmModule = await getEarlyModule();
      const res = await rpc.call("rebuild", {
        wasmUrl: resolvedWasmUrl,
        wasmModule,
        simd,
        state,
        probes,
        presetOnly,
        bakeBytes,
        tier,
        surfaceDetail,
        wantTracePack,
        traceMode,
      });
      cache.readouts = res.readouts;
      if (res.textureBindings) cache.textureBindings = res.textureBindings;
      return res;
    },
    async bakeProbes() {
      const res = await rpc.call("bakeProbes");
      if (res?.readouts) cache.readouts = res.readouts;
      return res;
    },
    async refreshReadouts() {
      const res = await rpc.call("readouts");
      if (res?.readouts) cache.readouts = res.readouts;
      return cache.readouts;
    },
    async setBaked(state, bakeBytes = null) {
      const res = await rpc.call("setBaked", { state, bakeBytes });
      if (res?.readouts) cache.readouts = res.readouts;
      return res;
    },
    async reset(state = null, bakeBytes = null) {
      const res = await rpc.call("reset", { state, bakeBytes });
      if (res?.readouts) cache.readouts = res.readouts;
      return res;
    },
    async frame(width, height) {
      const res = await rpc.call("frame", { width, height });
      cache.readouts = res.readouts;
      if (res.textureNeeds) cache.textureNeeds = res.textureNeeds;
      if (res.encodeMs > 0) reportBenchWorkerSample(0, res.encodeMs);
      return res.commands;
    },
    readouts() { return cache.readouts; },
    textureBindings() { return cache.textureBindings; },
    textureNeeds() { return cache.textureNeeds; },
    async meshes() { return (await rpc.call("meshes")).meshes; },
    async meshWears() { return (await rpc.call("meshWears")).wears; },
    async setLivedIn(age, use) { return rpc.call("setLivedIn", { age, use }); },
    async textures() { return (await rpc.call("textures")).textures; },
    async acousticLayout() { return (await rpc.call("acousticLayout")).acousticLayout; },
    async stepExposure(dt) {
      const res = await rpc.call("stepExposure", { dt });
      if (res?.readouts) cache.readouts = res.readouts;
      return res?.readouts;
    },
  };
}

function buildWorkerControlMethods(rpc) {
  return {
    step(forward, strafe, dt) { rpc.post("step", { forward, strafe, dt }); },
    look(dYaw, dPitch) { rpc.post("look", { dYaw, dPitch }); },
    setPose(x, y, z, yawRad, pitchRad) { rpc.post("setPose", { x, y, z, yawRad, pitchRad }); },
    reportFrameMs(ms) { rpc.post("reportFrameMs", { ms }); },
    setSurfaceDetail(enabled) { rpc.post("setSurfaceDetail", { enabled }); },
    setGpuDriven(enabled) { rpc.post("setGpuDriven", { enabled: Boolean(enabled) }); },
    setAirEnabled(enabled) { rpc.post("setAirEnabled", { enabled: Boolean(enabled) }); },
    invalidateSegments() { return rpc.call("invalidateSegments"); },
    setTextureBudget(bytes, bytesPerTexelX4 = 4) {
      rpc.post("setTextureBudget", { bytes, bytesPerTexelX4 });
    },
    setLightScales(s0, s1, s2, s3, sky) { rpc.post("setLightScales", { args: [s0, s1, s2, s3, sky] }); },
    setCarriedBox(t) { rpc.post("setCarriedBox", { t }); },
    setEv100(ev100) { rpc.post("setEv100", { ev100 }); },
    loadBake(bytes) { rpc.post("loadBake", { bytes }); },
    setBakeEnabled(enabled) { rpc.post("setBakeEnabled", { enabled }); },
    async packTraceScene() { return (await rpc.call("packTraceScene")).bytes; },
    async refitTraceScene() { return (await rpc.call("refitTraceScene")).bytes; },
    async traceCamera(width, height) { return (await rpc.call("traceCamera", { width, height })).floats; },
    photoBegin(width, height) { rpc.post("photoBegin", { width, height }); },
    async photoStep(budgetMs) { return (await rpc.call("photoStep", { budgetMs })).tiles; },
    async photoProgress() { return (await rpc.call("photoProgress")).progress; },
    async photoPixels() { return (await rpc.call("photoPixels")).pixels; },
    async photoStill() { return (await rpc.call("photoStill")).phase; },
    async causticMapCpu(resolution = 256) {
      return (await rpc.call("causticMapCpu", { resolution })).causticCpu ?? null;
    },
    async photoNoise(halfF32, fullF32, width, height) {
      const half = halfF32 instanceof Float32Array ? halfF32.slice() : new Float32Array(halfF32);
      const full = fullF32 instanceof Float32Array ? fullF32.slice() : new Float32Array(fullF32);
      return (await rpc.call("photoNoise", { half, full, width, height }, [half.buffer, full.buffer])).noise;
    },
    async photoNoiseTarget() { return (await rpc.call("photoConfig")).noiseTarget; },
    async photoMaxSpp() { return (await rpc.call("photoConfig")).maxSpp; },
  };
}

/**
 * Main-thread async view proxy backed by `room-worker.js`.
 * Heavy room construction, lazy probe baking, BVH packing/refit, and command
 * encoding run off the main thread while `readouts()` and `textureBindings()`
 * serve cached snapshots synchronously.
 */
export function createWorkerFlagshipClient({
  wasmUrl,
  simd = preferSimd(),
  workerUrl = new URL("./room-worker.js", import.meta.url),
  worker = null,
} = {}) {
  const resolvedWasmUrl = String(wasmUrl);
  const w = worker ?? new Worker(workerUrl, { type: "module" });
  const rpc = createWorkerRpc(w);
  const cache = { readouts: null, textureBindings: [], textureNeeds: new Uint32Array(0) };

  // Forward an early-compiled WebAssembly.Module when available so the worker
  // never issues a second `.wasm` fetch; otherwise start preloading right away.
  const earlyPending = takeEarlyModule(resolvedWasmUrl);
  const earlyPromise = earlyPending ? earlyPending.catch(() => null) : null;
  if (earlyPromise) {
    void earlyPromise.then((wasmModule) => {
      rpc.post("preload", { wasmUrl: resolvedWasmUrl, wasmModule, simd });
    });
  } else {
    rpc.post("preload", { wasmUrl: resolvedWasmUrl, simd });
  }
  const getEarlyModule = () => (earlyPromise ? earlyPromise : Promise.resolve(null));

  return {
    isWorker: true,
    ...buildWorkerSceneMethods(rpc, resolvedWasmUrl, simd, cache, getEarlyModule),
    ...buildWorkerControlMethods(rpc),
    free() { rpc.terminate(); },
  };
}
