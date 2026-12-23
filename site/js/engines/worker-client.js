// worker-client.js — main-thread client for `sim-worker.js`.
//
// Manages a dedicated module Web Worker per demo, handles FIFO RPC commands
// and autonomous streamed simulation states, maintains a 2-slot interpolation
// ring (`WorkerStateBuffer`), recycles retired `ArrayBuffer`s back to the
// worker in ping-pong fashion, and reports worker step/encode timings to
// `FramePacer` and `window.__browserBenchProbe`.

import {
  WorkerStateBuffer,
  collectTransferables,
} from "./worker-protocol.js";
import {
  WorkerGpuAssetQueue,
  reportBenchWorkerSample,
  resolveWorkerInitPayload,
  unpackWorkerState,
} from "./worker-gpu-queue.js";

export { unpackWorkerState };

/** Reports whether the current runtime supports module Web Workers. */
export function supportsWorker() {
  return typeof globalThis.Worker === "function";
}

/**
 * Whether a demo should opt into Web Worker execution.
 * Respects an explicit `options.worker` boolean, then `?worker=0|1` query
 * params and `#...&worker=0|1` hash params, otherwise `supportsWorker()`.
 */
export function preferWorker(options = {}) {
  if (typeof options?.worker === "boolean") {
    return options.worker ? supportsWorker() : false;
  }
  try {
    const search = globalThis.location?.search;
    if (typeof search === "string" && search.length > 1) {
      const q = new URLSearchParams(search).get("worker");
      if (q === "0" || q === "false") return false;
      if (q === "1" || q === "true") return supportsWorker();
    }
    const hash = globalThis.location?.hash;
    if (typeof hash === "string" && hash.length > 1) {
      const h = new URLSearchParams(hash.replace(/^#/, "")).get("worker");
      if (h === "0" || h === "false") return false;
      if (h === "1" || h === "true") return supportsWorker();
    }
  } catch {
    // Non-browser environment or restricted location access.
  }
  return supportsWorker();
}

function attachWorkerListeners(worker, onMessage, onError) {
  if (typeof worker.addEventListener === "function") {
    worker.addEventListener("message", onMessage);
    worker.addEventListener("error", onError);
  } else {
    worker.onmessage = onMessage;
    worker.onerror = onError;
  }
}

function handleWorkerClientMessage(client, msg) {
  if (!msg || typeof msg !== "object") return;
  if (msg.pool) client.lastPoolStats = msg.pool;
  if (msg.type === "ack") {
    const entry = client.pending.get(msg.id);
    if (!entry) return;
    client.pending.delete(msg.id);
    if (!msg.ok) { entry.reject(new Error(msg.error || "worker command failed")); return; }
    const res = msg.result;
    entry.resolve(res && typeof res === "object" && res.buffers ? client._ingestSnapshot(res) : res);
    return;
  }
  if (msg.type === "state") {
    const entry = client._ingestSnapshot(msg.state, msg.seq);
    if (msg.isLoop && !client.terminated) client.worker.postMessage({ type: "frameAck", seq: msg.seq });
    for (const fn of client.stateListeners) fn(entry, msg);
    return;
  }
  if (msg.type === "loopDone") {
    for (const fn of client.loopDoneListeners) fn(msg);
    return;
  }
  if (msg.type === "error") client._rejectAll(new Error(msg.message || "worker error"));
}

/**
 * Main-thread client talking to one `sim-worker.js` instance.
 *
 * Keeps the last two states in a `WorkerStateBuffer` for display-rate
 * smoothness interpolation, queues dirty mesh/texture uploads so none are
 * dropped between rAF ticks, and transfers retired `ArrayBuffer`s back to
 * the worker for zero-copy ping-pong reuse.
 */
export class SimWorkerClient {
  constructor({
    worker = null,
    workerUrl = new URL("./sim-worker.js", import.meta.url),
    stepDurationMs = 1000 / 60,
    nowMs = () => performance.now(),
  } = {}) {
    this.worker = worker ?? new Worker(workerUrl, { type: "module" });
    this.nowMs = nowMs;
    this.nextId = 1;
    this.pending = new Map();
    this.stateListeners = new Set();
    this.loopDoneListeners = new Set();
    this.gpuQueue = new WorkerGpuAssetQueue((entries) => this.recycleBuffers(entries));
    this.lastPoolStats = null;
    this.lastStepMs = 0;
    this.lastEncodeMs = 0;
    this.terminated = false;
    this.abiVersion = 0;
    this.engine = null;
    this.adapter = "raw";
    this.threads = 1;
    this.isThreaded = false;
    this.mtReason = null;
    this.crossOriginIsolated = Boolean(globalThis.crossOriginIsolated);
    this.ring = new WorkerStateBuffer({ stepDurationMs, onRecycle: (entries) => this.recycleBuffers(entries) });
    this._onMessage = (ev) => handleWorkerClientMessage(this, ev?.data ?? ev);
    this._onError = (err) => this._rejectAll(new Error(err?.message ?? "simulation worker error"));
    attachWorkerListeners(this.worker, this._onMessage, this._onError);
  }

  _rejectAll(err) {
    for (const { reject } of this.pending.values()) reject(err);
    this.pending.clear();
  }

  /** Drains queued meshes and textures into `exec` and recycles texture buffers. */
  flushGpuAssets(exec) { return this.gpuQueue.flush(exec); }

  /** Marks texture IDs managed by progressive `.sbtex` streaming so fallback syncs skip them. */
  markStreamedTextureIds(ids) { this.gpuQueue.markStreamedTextureIds(ids); }

  /** Resets tracked GPU upload queues (e.g. on scene rebuild). */
  resetGpuAssets() { this.gpuQueue.reset(); }

  _ingestSnapshot(raw, seq = null) {
    const unpacked = unpackWorkerState(raw);
    if (seq !== null) unpacked.seq = seq;
    this.gpuQueue.enqueue(unpacked);
    if (unpacked.stepMs > 0) this.lastStepMs = unpacked.stepMs;
    if (unpacked.encodeMs > 0) this.lastEncodeMs = unpacked.encodeMs;
    if (unpacked.stepMs > 0 || unpacked.encodeMs > 0) {
      reportBenchWorkerSample(unpacked.stepMs || 0, unpacked.encodeMs || 0);
    }
    return this.ring.push(unpacked, this.nowMs());
  }

  /** Transfers retired `ArrayBuffer`s back to the worker's `TransferPool`. */
  recycleBuffers(entries) {
    if (this.terminated || !Array.isArray(entries) || entries.length === 0) return;
    const valid = entries.filter((e) => e && e.buffer instanceof ArrayBuffer && e.buffer.byteLength > 0);
    const transfer = collectTransferables(valid);
    if (transfer.length === 0) return;
    try { this.worker.postMessage({ type: "recycle", buffers: valid }, transfer); } catch { /* teardown */ }
  }

  _request(payload, transfer = []) {
    if (this.terminated) return Promise.reject(new Error("simulation worker terminated"));
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.worker.postMessage({ ...payload, id }, transfer);
    });
  }

  /** Loads a bridge `.wasm` inside the worker and selects its adapter. */
  async init({
    wasmUrl,
    wasmBytes = null,
    wasmModule = null,
    engine,
    adapter = "raw",
    simd,
    threads = false,
    mtDisabled = false,
    spec = null,
  }) {
    const { resolvedUrl, resolvedModule, bytesPayload, transfer } = await resolveWorkerInitPayload({
      wasmUrl,
      wasmBytes,
      wasmModule,
      threads,
      mtDisabled,
    });
    const info = await this._request(
      {
        type: "init",
        wasmUrl: resolvedUrl,
        wasmBytes: bytesPayload,
        wasmModule: resolvedModule,
        engine,
        adapter,
        simd,
        threads,
        mtDisabled,
        spec,
      },
      transfer,
    );
    this.engine = info.engine;
    this.adapter = info.adapter;
    this.abiVersion = info.abiVersion;
    this.threads = info.threads ?? 1;
    this.isThreaded = Boolean(info.isThreaded);
    this.mtReason = info.mtReason ?? null;
    this.crossOriginIsolated = Boolean(info.crossOriginIsolated ?? globalThis.crossOriginIsolated);
    return info;
  }

  cmd(op, args = {}) { return this._request({ type: "cmd", op, args }); }
  sendInput(input, { encode = true, loopArgs = null } = {}) {
    if (!this.terminated) this.worker.postMessage({ type: "input", input, encode, loopArgs });
  }
  startLoop({ intervalMs = 1000 / 60, loopArgs = {}, maxSteps = Infinity, immediate = true, maxInFlight = 1 } = {}) {
    this.ring.stepDurationMs = Math.max(4, intervalMs);
    return this._request({ type: "startLoop", intervalMs, loopArgs, maxSteps, immediate, maxInFlight });
  }
  stopLoop() { return this.terminated ? Promise.resolve({ running: false }) : this._request({ type: "stopLoop" }); }
  stats() { return this._request({ type: "stats" }); }
  onState(fn) { this.stateListeners.add(fn); return () => this.stateListeners.delete(fn); }
  onLoopDone(fn) { this.loopDoneListeners.add(fn); return () => this.loopDoneListeners.delete(fn); }
  sample(nowMs = this.nowMs(), options = {}) { return this.ring.sample(nowMs, options); }
  latest() { return this.ring.curr; }
  clearState() { this.ring.clear(); }

  /** Cleanly terminates the underlying worker and rejects any in-flight RPCs. */
  terminate() {
    if (this.terminated) return;
    this.terminated = true;
    this.ring.prev = null;
    this.ring.curr = null;
    this.gpuQueue.reset();
    this._rejectAll(new Error("simulation worker terminated"));
    if (typeof this.worker.terminate === "function") this.worker.terminate();
    else if (typeof this.worker.close === "function") this.worker.close();
  }
}

/**
 * Creates and initializes a `SimWorkerClient` for any simbiguity `.wasm` bridge,
 * inheriting the page's SIMD choice and resolving relative URLs cleanly.
 */
export async function createWorkerBridge(source, spec, options = {}) {
  const client = new SimWorkerClient({
    worker: options.workerInstance ?? null,
    workerUrl: options.workerUrl,
    stepDurationMs: options.stepDurationMs ?? 1000 / 60,
    nowMs: options.nowMs,
  });
  const isUrl = typeof source === "string" || source instanceof URL;
  const wasmUrl = isUrl ? new URL(source, globalThis.location?.href ?? import.meta.url).href : null;
  const wasmModule = source instanceof WebAssembly.Module ? source : null;
  const wasmBytes = !isUrl && !wasmModule && (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) ? source : null;
  await client.init({
    wasmUrl,
    wasmBytes,
    wasmModule,
    engine: spec?.engine ?? options.engine ?? null,
    adapter: options.adapter ?? "raw",
    simd: options.simd,
    threads: options.threads ?? false,
    mtDisabled: options.mtDisabled ?? false,
    spec: spec ? { engine: spec.engine, abiVersion: spec.abiVersion, exports: [...spec.exports] } : null,
  });
  return client;
}
