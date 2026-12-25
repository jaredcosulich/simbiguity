// worker-gpu-queue.js — worker snapshot unpacking, GPU mesh/texture upload
// staging queue, and ping-pong texture buffer recycling for `SimWorkerClient`.

import { takeEarlyModule } from "../early-start.js";
import { canUseThreads } from "./wasm-threads.js";
import { unpackBufferMap, unpackTypedArray } from "./worker-protocol.js";

/** Unpacks a worker state payload into live TypedArray views + owned buffer list. */
export function unpackWorkerState(raw) {
  if (!raw || typeof raw !== "object") return raw;
  const { views, owned } = unpackBufferMap(raw.buffers);
  let meshes = null;
  if (Array.isArray(raw.meshes)) {
    meshes = raw.meshes.map((m) => ({
      id: m.id,
      vertices: unpackTypedArray(m.vertices),
      indices: unpackTypedArray(m.indices),
      surface: m.surface ? unpackTypedArray(m.surface) : null,
      skin: m.skin ? unpackTypedArray(m.skin) : null,
    }));
  }
  let textures = null;
  if (Array.isArray(raw.textures)) {
    textures = raw.textures.map((t) => ({
      id: t.id,
      width: t.width,
      height: t.height,
      srgb: Boolean(t.srgb),
      pixels: unpackTypedArray(t.pixels),
    }));
  }
  return {
    ...raw,
    buffers: views,
    commands: views.commands ?? null,
    meshes,
    textures,
    ownedBuffers: owned,
  };
}

/** Records worker step/encode timing into browser-bench probe when present. */
export function reportBenchWorkerSample(stepMs, encodeMs) {
  const probe = globalThis.window?.__browserBenchProbe;
  if (probe && typeof probe.recordWorkerSample === "function") {
    probe.recordWorkerSample(stepMs, encodeMs);
  }
}

/** Clones an ArrayBuffer or TypedArray slice for transferable worker `init`. */
export function cloneTransferableWasmBytes(wasmBytes, transfer) {
  if (wasmBytes instanceof ArrayBuffer) {
    const copy = wasmBytes.slice(0);
    transfer.push(copy);
    return copy;
  }
  if (ArrayBuffer.isView(wasmBytes)) {
    const copy = wasmBytes.buffer.slice(wasmBytes.byteOffset, wasmBytes.byteOffset + wasmBytes.byteLength);
    transfer.push(copy);
    return copy;
  }
  return null;
}

/**
 * Resolves the `wasmUrl`, optional early-compiled `WebAssembly.Module` (skipped
 * when multithreaded `.mt.wasm` is expected), and transferable `wasmBytes` for
 * `SimWorkerClient.init`.
 */
export async function resolveWorkerInitPayload({
  wasmUrl,
  wasmBytes = null,
  wasmModule = null,
  threads = false,
  mtDisabled = false,
}) {
  const resolvedUrl = wasmUrl instanceof URL ? wasmUrl.href : (typeof wasmUrl === "string" ? wasmUrl : null);
  const expectThreaded = Boolean(threads) && canUseThreads({ mtDisabled, isMainThread: false });
  let resolvedModule = wasmModule;
  if (!expectThreaded && !resolvedModule && !wasmBytes && resolvedUrl) {
    const early = takeEarlyModule(resolvedUrl);
    if (early) {
      try {
        resolvedModule = await early;
      } catch {
        resolvedModule = null;
      }
    }
  }
  const transfer = [];
  const bytesPayload = cloneTransferableWasmBytes(wasmBytes, transfer);
  return { resolvedUrl, resolvedModule, bytesPayload, transfer };
}

/**
 * Accumulates dirty meshes and textures from incoming worker snapshots so none
 * are dropped between display ticks, then uploads them to a renderer executor
 * and recycles uploaded/superseded texture `ArrayBuffer`s back to the worker.
 */
export class WorkerGpuAssetQueue {
  constructor(onRecycle) {
    this.onRecycle = onRecycle;
    this.pendingMeshes = new Map();
    this.pendingTextures = new Map();
    this.streamedTextureIds = new Set();
    this.uploadedTextureIds = new Set();
    this.lastMeshVersion = -1;
    this.lastTextureVersion = -1;
  }

  /** Marks texture IDs upgraded by progressive `.sbtex` streaming so later worker syncs keep them. */
  markStreamedTextureIds(ids) {
    for (const id of ids || []) this.streamedTextureIds.add(id);
  }

  /** Enqueues meshes/textures from an unpacked snapshot, recycling superseded textures. */
  enqueue(unpacked) {
    if (Array.isArray(unpacked.meshes)) {
      for (const m of unpacked.meshes) this.pendingMeshes.set(m.id, m);
    }
    if (Array.isArray(unpacked.textures)) {
      const superseded = [];
      for (const t of unpacked.textures) {
        const prev = this.pendingTextures.get(t.id);
        if (prev?.pixels?.buffer instanceof ArrayBuffer && prev.pixels.buffer.byteLength > 0) {
          superseded.push({ channel: `tex_${t.id}`, buffer: prev.pixels.buffer });
        }
        this.pendingTextures.set(t.id, t);
      }
      if (superseded.length > 0 && this.onRecycle) this.onRecycle(superseded);
    }
    if (typeof unpacked.meshVersion === "number") this.lastMeshVersion = unpacked.meshVersion;
    if (typeof unpacked.textureVersion === "number") this.lastTextureVersion = unpacked.textureVersion;
  }

  /** Uploads queued meshes and textures into `exec` and recycles texture buffers. */
  flush(exec) {
    if (!exec) return false;
    let uploaded = false;
    if (this.pendingMeshes.size > 0) {
      for (const m of this.pendingMeshes.values()) {
        if (m.vertices && m.vertices.length > 0 && m.indices && m.indices.length > 0) {
          exec.uploadMesh(m.id, m.vertices, m.indices, m.surface ?? null, null, m.skin ?? null);
          uploaded = true;
        }
      }
      this.pendingMeshes.clear();
    }
    if (this.pendingTextures.size > 0) {
      const toRecycle = [];
      for (const t of this.pendingTextures.values()) {
        if (t.pixels && t.width > 0 && t.height > 0) {
          const skipStreamed = this.streamedTextureIds.has(t.id) && this.uploadedTextureIds.has(t.id);
          if (!skipStreamed) {
            exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
            this.uploadedTextureIds.add(t.id);
            uploaded = true;
          }
          if (t.pixels.buffer instanceof ArrayBuffer && t.pixels.buffer.byteLength > 0) {
            toRecycle.push({ channel: `tex_${t.id}`, buffer: t.pixels.buffer });
          }
        }
      }
      this.pendingTextures.clear();
      if (toRecycle.length > 0 && this.onRecycle) this.onRecycle(toRecycle);
    }
    return uploaded;
  }

  /** Clears queued assets and version counters (e.g. on scene rebuild). */
  reset() {
    this.pendingMeshes.clear();
    this.pendingTextures.clear();
    this.streamedTextureIds.clear();
    this.uploadedTextureIds.clear();
    this.lastMeshVersion = -1;
    this.lastTextureVersion = -1;
  }
}
