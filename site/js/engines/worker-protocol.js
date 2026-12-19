// worker-protocol.js — shared ping-pong transferable ArrayBuffer pool,
// 2-state fixed-step interpolation ring, and command-buffer transform blender
// used by `sim-worker.js` and `worker-client.js`. Pure ES module (zero DOM).

import { INSTANCE_TRANSFORM_STRIDE, MAGIC, VERSION } from "../command-decode.js";

const DTYPE_CTORS = Object.freeze({
  u8: Uint8Array,
  u8c: Uint8ClampedArray,
  u16: Uint16Array,
  u32: Uint32Array,
  f32: Float32Array,
  f64: Float64Array,
});

/** Maps a TypedArray view to its compact protocol dtype tag. */
export function dtypeOf(view) {
  if (view instanceof Float32Array) return "f32";
  if (view instanceof Float64Array) return "f64";
  if (view instanceof Uint32Array) return "u32";
  if (view instanceof Uint16Array) return "u16";
  if (view instanceof Uint8ClampedArray) return "u8c";
  if (view instanceof Uint8Array) return "u8";
  throw new TypeError(`unsupported typed array view: ${view?.constructor?.name ?? typeof view}`);
}

/**
 * Ping-pong transferable `ArrayBuffer` pool keyed by channel name.
 *
 * The worker acquires a recycled `ArrayBuffer` for each output channel, copies
 * WASM linear memory into it, and transfers ownership via `postMessage`. Once
 * the main thread retires an older state from its 2-slot interpolation ring,
 * it transfers the `ArrayBuffer` back to `recycle()` for zero-allocation reuse.
 */
export class TransferPool {
  constructor(maxPerChannel = 4) {
    this.maxPerChannel = Math.max(1, maxPerChannel);
    this.channels = new Map();
    this.allocated = 0;
    this.reused = 0;
    this.transferredBytes = 0;
    this.recycledCount = 0;
  }

  /** Acquires an `ArrayBuffer` of at least `byteLength` bytes for `channel`. */
  acquire(channel, byteLength) {
    const need = Math.max(0, byteLength | 0);
    const list = this.channels.get(channel);
    if (list && list.length > 0) {
      for (let i = list.length - 1; i >= 0; i--) {
        const buf = list[i];
        if (buf.byteLength >= need) {
          list.splice(i, 1);
          this.reused += 1;
          return buf;
        }
      }
      // Drop undersized recycled buffers so memory stays bounded.
      list.length = 0;
    }
    this.allocated += 1;
    // Round up to next power-of-two capacity (min 256 B) so gradually growing
    // simulation buffers (history, tree instances, commands) stay ping-pong
    // reusable across hundreds of steps without per-step reallocations.
    let cap = 256;
    while (cap < need) cap *= 2;
    return new ArrayBuffer(need === 0 ? 0 : cap);
  }

  /**
   * Copies `view` into a pooled `ArrayBuffer` for `channel`, appends the buffer
   * to `transferList`, and returns a serializable packed view descriptor.
   */
  pack(channel, view, transferList) {
    const dtype = dtypeOf(view);
    const byteLength = view.byteLength;
    const length = view.length;
    if (byteLength === 0) {
      return { channel, dtype, length: 0, byteLength: 0, buffer: null };
    }
    const buf = this.acquire(channel, byteLength);
    new Uint8Array(buf, 0, byteLength).set(
      new Uint8Array(view.buffer, view.byteOffset, byteLength),
    );
    if (transferList) transferList.push(buf);
    this.transferredBytes += byteLength;
    return { channel, dtype, length, byteLength, buffer: buf };
  }

  /** Returns recycled `{ channel, buffer }` entries sent back by the main thread. */
  recycle(entries) {
    if (!Array.isArray(entries)) return;
    for (const item of entries) {
      if (!item || !(item.buffer instanceof ArrayBuffer) || item.buffer.byteLength === 0) continue;
      const channel = typeof item.channel === "string" ? item.channel : "default";
      let list = this.channels.get(channel);
      if (!list) {
        list = [];
        this.channels.set(channel, list);
      }
      if (list.length < this.maxPerChannel) {
        list.push(item.buffer);
        this.recycledCount += 1;
      }
    }
  }

  /** Returns pool allocation and ping-pong reuse counters. */
  stats() {
    let pooled = 0;
    for (const list of this.channels.values()) pooled += list.length;
    return {
      allocated: this.allocated,
      reused: this.reused,
      recycledCount: this.recycledCount,
      pooled,
      transferredBytes: this.transferredBytes,
    };
  }
}

/** Reconstructs a TypedArray view from a packed descriptor without copying. */
export function unpackTypedArray(packed) {
  if (!packed) return null;
  const Ctor = DTYPE_CTORS[packed.dtype];
  if (!Ctor) throw new TypeError(`unknown packed dtype: ${String(packed.dtype)}`);
  if (!packed.buffer || packed.length === 0) return new Ctor(0);
  return new Ctor(packed.buffer, 0, packed.length);
}

/**
 * Unpacks a map of `{ key: packedDescriptor }` into `{ views, ownedBuffers }`,
 * keeping track of each transferable `{ channel, buffer }` for later ping-pong
 * recycling back to the worker.
 */
export function unpackBufferMap(packedMap) {
  const views = {};
  const owned = [];
  if (!packedMap || typeof packedMap !== "object") return { views, owned };
  for (const [key, desc] of Object.entries(packedMap)) {
    if (!desc) {
      views[key] = null;
      continue;
    }
    views[key] = unpackTypedArray(desc);
    if (desc.buffer instanceof ArrayBuffer && desc.buffer.byteLength > 0) {
      owned.push({ channel: desc.channel || key, buffer: desc.buffer });
    }
  }
  return { views, owned };
}

/** Deduplicates non-detached `ArrayBuffer`s into a `postMessage` transfer list. */
export function collectTransferables(entries) {
  const seen = new Set();
  const out = [];
  if (!Array.isArray(entries)) return out;
  for (const item of entries) {
    const buf = item instanceof ArrayBuffer ? item : item?.buffer;
    if (buf instanceof ArrayBuffer && buf.byteLength > 0 && !seen.has(buf)) {
      seen.add(buf);
      out.push(buf);
    }
  }
  return out;
}

/**
 * Smoothly interpolates `op 30` (`instancedXform`: pos+scale, quat, tint) and
 * `op 9` (`instanced`: xyz offsets) payloads between two matching draw-command
 * buffers at blend factor `alpha ∈ [0, 1]`.
 *
 * Returns `currWords` untouched whenever `alpha >= 1`, `prevWords` is absent,
 * or the command structure/instance counts differ between frames. When a
 * reusable `scratch` `Uint32Array` is provided, performs zero heap allocations.
 */
export function interpolateCommandBuffer(prevWords, currWords, alpha, scratch = null) {
  if (!currWords || currWords.length < 2) return currWords;
  if (!prevWords || prevWords.length !== currWords.length) return currWords;
  const t = Number.isFinite(alpha) ? Math.max(0, Math.min(1, alpha)) : 1;
  if (t >= 1 - 1e-4) return currWords;
  if (t <= 1e-4) return prevWords;
  if (
    currWords[0] !== MAGIC || currWords[1] !== VERSION
    || prevWords[0] !== MAGIC || prevWords[1] !== VERSION
  ) {
    return currWords;
  }

  // First verify opcode headers and variable counts match so we never emit a
  // partial command buffer if topology changed.
  let i = 2;
  let hasBlendable = false;
  while (i < currWords.length) {
    const hdr = currWords[i];
    if (prevWords[i] !== hdr) return currWords;
    const op = hdr & 0xff;
    const len = hdr >>> 8;
    const p = i + 1;
    if (p + len > currWords.length) return currWords;
    if (op === 30 || op === 9) {
      if (prevWords[p] !== currWords[p]) return currWords;
      if (currWords[p] > 0) hasBlendable = true;
    }
    i = p + len;
  }
  if (!hasBlendable) return currWords;

  const out = scratch && scratch.length >= currWords.length
    ? scratch.subarray(0, currWords.length)
    : new Uint32Array(currWords.length);
  out.set(currWords);

  const prevF = new Float32Array(prevWords.buffer, prevWords.byteOffset, prevWords.length);
  const currF = new Float32Array(currWords.buffer, currWords.byteOffset, currWords.length);
  const outF = new Float32Array(out.buffer, out.byteOffset, out.length);
  const inv = 1 - t;

  i = 2;
  while (i < currWords.length) {
    const hdr = currWords[i];
    const op = hdr & 0xff;
    const len = hdr >>> 8;
    const p = i + 1;
    if (op === 30) {
      const count = currWords[p];
      let base = p + 1;
      for (let k = 0; k < count; k++, base += INSTANCE_TRANSFORM_STRIDE) {
        // Position (xyz) and uniform scale.
        outF[base] = prevF[base] * inv + currF[base] * t;
        outF[base + 1] = prevF[base + 1] * inv + currF[base + 1] * t;
        outF[base + 2] = prevF[base + 2] * inv + currF[base + 2] * t;
        outF[base + 3] = prevF[base + 3] * inv + currF[base + 3] * t;

        // Orientation quaternion (shortest-path normalized lerp).
        const ax = prevF[base + 4];
        const ay = prevF[base + 5];
        const az = prevF[base + 6];
        const aw = prevF[base + 7];
        let bx = currF[base + 4];
        let by = currF[base + 5];
        let bz = currF[base + 6];
        let bw = currF[base + 7];
        if (ax * bx + ay * by + az * bz + aw * bw < 0) {
          bx = -bx; by = -by; bz = -bz; bw = -bw;
        }
        const qx = ax * inv + bx * t;
        const qy = ay * inv + by * t;
        const qz = az * inv + bz * t;
        const qw = aw * inv + bw * t;
        const qLen = Math.hypot(qx, qy, qz, qw);
        if (qLen > 1e-6) {
          outF[base + 4] = qx / qLen;
          outF[base + 5] = qy / qLen;
          outF[base + 6] = qz / qLen;
          outF[base + 7] = qw / qLen;
        }

        // Per-instance RGBA tint.
        outF[base + 8] = prevF[base + 8] * inv + currF[base + 8] * t;
        outF[base + 9] = prevF[base + 9] * inv + currF[base + 9] * t;
        outF[base + 10] = prevF[base + 10] * inv + currF[base + 10] * t;
        outF[base + 11] = prevF[base + 11] * inv + currF[base + 11] * t;
      }
    } else if (op === 9) {
      const count = currWords[p];
      const start = p + 1;
      const end = start + count * 3;
      for (let j = start; j < end; j++) {
        outF[j] = prevF[j] * inv + currF[j] * t;
      }
    }
    i = p + len;
  }
  return out;
}

/** Linearly interpolates selected finite numeric fields between `prev` and `curr`. */
export function interpolateNumericFields(prev, curr, alpha, keys) {
  if (!curr || !prev || alpha >= 1 - 1e-4) return curr;
  if (alpha <= 1e-4) return prev;
  const out = { ...curr };
  const inv = 1 - alpha;
  for (const key of keys) {
    const a = prev[key];
    const b = curr[key];
    if (typeof a === "number" && typeof b === "number" && Number.isFinite(a) && Number.isFinite(b)) {
      out[key] = a * inv + b * alpha;
    }
  }
  return out;
}

/**
 * Two-slot simulation state ring holding `(prev, curr)` for display-rate
 * fixed-step interpolation and automatic ping-pong `ArrayBuffer` recycling.
 */
export class WorkerStateBuffer {
  constructor({ stepDurationMs = 1000 / 60, onRecycle = null } = {}) {
    this.prev = null;
    this.curr = null;
    this.stepDurationMs = Math.max(1, stepDurationMs);
    this.onRecycle = onRecycle;
    this.scratchWords = null;
    this.pushedCount = 0;
  }

  /**
   * Pushes a freshly unpacked worker state snapshot into the ring, retiring
   * the previous oldest slot and immediately invoking `onRecycle` with its
   * transferable `ArrayBuffer`s.
   */
  push(snapshot, nowMs = performance.now()) {
    const entry = { ...snapshot, receivedAt: nowMs };
    const evicted = this.prev;
    if (this.curr) {
      const dt = nowMs - this.curr.receivedAt;
      if (Number.isFinite(dt) && dt > 2 && dt < 2000) {
        this.stepDurationMs = this.stepDurationMs * 0.7 + dt * 0.3;
      }
    }
    this.prev = this.curr;
    this.curr = entry;
    this.pushedCount += 1;
    if (evicted && evicted.ownedBuffers?.length > 0 && this.onRecycle) {
      this.onRecycle(evicted.ownedBuffers);
      evicted.ownedBuffers = [];
    }
    return entry;
  }

  /** Clears both slots (e.g. on preset rebuild) and recycles held buffers. */
  clear() {
    const toRecycle = [];
    if (this.prev?.ownedBuffers?.length) toRecycle.push(...this.prev.ownedBuffers);
    if (this.curr?.ownedBuffers?.length) toRecycle.push(...this.curr.ownedBuffers);
    this.prev = null;
    this.curr = null;
    if (toRecycle.length > 0 && this.onRecycle) this.onRecycle(toRecycle);
  }

  /** Returns the current display-rate interpolation fraction `alpha ∈ [0, 1]`. */
  alpha(nowMs = performance.now()) {
    if (!this.curr || !this.prev) return 1;
    const elapsed = Math.max(0, nowMs - this.curr.receivedAt);
    return Math.max(0, Math.min(1, elapsed / Math.max(1, this.stepDurationMs)));
  }

  /**
   * Samples the interpolated command buffer and state metadata at `nowMs`.
   * Reuses an internal scratch `Uint32Array` to avoid per-frame allocations.
   */
  sample(nowMs = performance.now(), { interpolate = true } = {}) {
    if (!this.curr) return null;
    const a = interpolate ? this.alpha(nowMs) : 1;
    const currWords = this.curr.commands ?? null;
    const prevWords = this.prev?.commands ?? null;
    let commands = currWords;
    if (interpolate && currWords && prevWords && currWords.length > 0) {
      if (!this.scratchWords || this.scratchWords.length < currWords.length) {
        this.scratchWords = new Uint32Array(currWords.length);
      }
      commands = interpolateCommandBuffer(prevWords, currWords, a, this.scratchWords);
    }
    return {
      alpha: a,
      prev: this.prev,
      curr: this.curr,
      commands,
      seq: this.curr.seq ?? this.pushedCount,
    };
  }
}
