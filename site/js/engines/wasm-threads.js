// wasm-threads.js — minimal, zero-dependency host for `wasm32-wasip1-threads`
// `.mt.wasm` bridges. Provides `canUseThreads()`, URL rewriting, minimal
// `wasi_snapshot_preview1` + `wasi.thread-spawn` imports, and a pre-warmed
// Web Worker pool executing `wasi_thread_start(tid, arg)` over a shared
// `WebAssembly.Memory`.

import {
  DEFAULT_INITIAL_PAGES,
  DEFAULT_MAX_PAGES,
  MAX_AUTO_THREADS,
  WasmExit,
  canUseThreads,
  isMtDisabled,
  mtDisabledReason,
  mtWasmUrlFor,
  recommendedThreads,
} from "./wasm-threads-env.js";

export {
  DEFAULT_INITIAL_PAGES,
  DEFAULT_MAX_PAGES,
  MAX_AUTO_THREADS,
  WasmExit,
  canUseThreads,
  isMtDisabled,
  mtDisabledReason,
  mtWasmUrlFor,
  recommendedThreads,
};

function decodeSharedUtf8(decoder, buffer, ptr, len) {
  if (len <= 0) return "";
  // TextDecoder rejects SharedArrayBuffer-backed views in browsers and Node.
  const copy = new Uint8Array(buffer, ptr, len).slice();
  return decoder.decode(copy);
}

/**
 * Builds the minimal `env`, `wasi`, and `wasi_snapshot_preview1` import object
 * required by `wasm32-wasip1-threads` reactor cdylibs.
 * @param {WebAssembly.Memory} memory shared linear memory
 * @param {(startArg: number) => number} spawn host callback for `wasi.thread-spawn`
 * @param {{ onWrite?: (fd: number, text: string) => void }} [opts]
 */
export function wasiImports(memory, spawn, opts = {}) {
  const decoder = new TextDecoder();
  const onWrite = opts.onWrite ?? ((fd, text) => {
    const trimmed = text.replace(/\n$/, "");
    if (!trimmed) return;
    if (fd === 2) console.error(`[wasm] ${trimmed}`);
    else console.log(`[wasm] ${trimmed}`);
  });

  const view = () => new DataView(memory.buffer);
  const nowNs = (clockId) => {
    if (clockId === 0) {
      return BigInt(Math.round(Date.now())) * 1_000_000n;
    }
    const perfNow = typeof globalThis.performance?.now === "function"
      ? globalThis.performance.now()
      : Date.now();
    return BigInt(Math.round(perfNow * 1_000_000));
  };

  return {
    env: { memory },
    wasi: {
      "thread-spawn": (startArg) => (typeof spawn === "function" ? (spawn(startArg) | 0) : -1),
    },
    wasi_snapshot_preview1: {
      fd_write(fd, iovsPtr, iovsLen, nwrittenPtr) {
        const dv = view();
        let total = 0;
        let out = "";
        for (let i = 0; i < iovsLen; i++) {
          const base = iovsPtr + i * 8;
          const ptr = dv.getUint32(base, true);
          const len = dv.getUint32(base + 4, true);
          if (len > 0) {
            out += decodeSharedUtf8(decoder, memory.buffer, ptr, len);
            total += len;
          }
        }
        if (out.length > 0) onWrite(fd, out);
        dv.setUint32(nwrittenPtr, total >>> 0, true);
        return 0;
      },
      proc_exit(code) {
        throw new WasmExit(code | 0);
      },
      clock_time_get(clockId, _precision, outPtr) {
        view().setBigUint64(outPtr, nowNs(clockId), true);
        return 0;
      },
      clock_res_get(_clockId, outPtr) {
        view().setBigUint64(outPtr, 1_000n, true);
        return 0;
      },
      random_get(bufPtr, bufLen) {
        if (bufLen > 0) {
          // crypto.getRandomValues rejects SharedArrayBuffer views directly.
          const tmp = new Uint8Array(bufLen);
          if (typeof globalThis.crypto?.getRandomValues === "function") {
            globalThis.crypto.getRandomValues(tmp);
          } else {
            for (let i = 0; i < bufLen; i++) tmp[i] = (i * 131 + 17) & 0xff;
          }
          new Uint8Array(memory.buffer, bufPtr, bufLen).set(tmp);
        }
        return 0;
      },
      environ_sizes_get(countPtr, bufSizePtr) {
        const dv = view();
        dv.setUint32(countPtr, 0, true);
        dv.setUint32(bufSizePtr, 0, true);
        return 0;
      },
      environ_get() {
        return 0;
      },
      args_sizes_get(argcPtr, argvBufSizePtr) {
        const dv = view();
        dv.setUint32(argcPtr, 0, true);
        dv.setUint32(argvBufSizePtr, 0, true);
        return 0;
      },
      args_get() {
        return 0;
      },
      sched_yield() {
        return 0;
      },
      fd_close() {
        return 0;
      },
      fd_seek(_fd, _offset, _whence, newOffsetPtr) {
        if (newOffsetPtr) view().setBigUint64(newOffsetPtr, 0n, true);
        return 0;
      },
      fd_fdstat_get(_fd, statPtr) {
        if (statPtr) new Uint8Array(memory.buffer, statPtr, 24).fill(0);
        return 0;
      },
      poll_oneoff(_inPtr, _outPtr, _nsubscriptions, neventsPtr) {
        if (neventsPtr) view().setUint32(neventsPtr, 0, true);
        return 0;
      },
    },
  };
}

function defaultCreateWorker(workerUrl) {
  return new Worker(workerUrl, { type: "module" });
}

function attachWorkerMessage(worker, handler) {
  if (typeof worker.addEventListener === "function") {
    worker.addEventListener("message", (ev) => handler(ev?.data ?? ev));
  } else if (typeof worker.on === "function") {
    worker.on("message", handler);
  } else {
    worker.onmessage = (ev) => handler(ev?.data ?? ev);
  }
}

function prewarmWorker(worker, module, memory, idlePool) {
  return new Promise((resolve, reject) => {
    let settled = false;
    attachWorkerMessage(worker, (msg) => {
      if (!msg || typeof msg !== "object") return;
      if (msg.type === "ready" && !settled) {
        settled = true;
        idlePool.push(worker);
        resolve(worker);
        return;
      }
      if (msg.type === "error" && !settled) {
        settled = true;
        reject(new Error(msg.error || "wasm thread worker failed to initialize"));
        return;
      }
      if (msg.type === "done") {
        idlePool.push(worker);
      }
    });
    worker.postMessage({ type: "init", module, memory });
  });
}

/**
 * Instantiates a `wasm32-wasip1-threads` `WebAssembly.Module` with a shared
 * `WebAssembly.Memory`, pre-warms `threads - 1` thread workers, wires
 * `wasi.thread-spawn`, and calls `_initialize()` once on the owning instance.
 *
 * @param {WebAssembly.Module} module
 * @param {number} [threads]
 * @param {{
 *   initialPages?: number,
 *   maximumPages?: number,
 *   memory?: WebAssembly.Memory,
 *   workerUrl?: URL | string,
 *   createWorker?: () => object,
 *   onWrite?: (fd: number, text: string) => void,
 * }} [opts]
 */
export async function instantiateThreaded(module, threads = recommendedThreads(), opts = {}) {
  const targetThreads = Math.max(1, Math.min(16, Math.floor(threads || 1)));
  const memory = opts.memory ?? new WebAssembly.Memory({
    initial: opts.initialPages ?? DEFAULT_INITIAL_PAGES,
    maximum: opts.maximumPages ?? DEFAULT_MAX_PAGES,
    shared: true,
  });
  const workerUrl = opts.workerUrl ?? new URL("./wasm-thread-worker.js", import.meta.url);
  const createWorker = opts.createWorker ?? (() => defaultCreateWorker(workerUrl));

  const allWorkers = [];
  const idleWorkers = [];
  const prewarmCount = Math.max(0, targetThreads - 1);
  if (prewarmCount > 0) {
    const readyPromises = [];
    for (let i = 0; i < prewarmCount; i++) {
      const w = createWorker();
      allWorkers.push(w);
      readyPromises.push(prewarmWorker(w, module, memory, idleWorkers));
    }
    await Promise.all(readyPromises);
  }

  let nextTid = 1;
  let terminated = false;

  const spawn = (startArg) => {
    if (terminated) return -1;
    const tid = nextTid++;
    const existing = idleWorkers.pop();
    if (existing) {
      existing.postMessage({ type: "start", tid, arg: startArg });
      return tid;
    }
    // On-demand fallback if a caller spawns more threads than pre-warmed.
    const extra = createWorker();
    allWorkers.push(extra);
    attachWorkerMessage(extra, (msg) => {
      if (msg && msg.type === "done" && !terminated) {
        idleWorkers.push(extra);
      }
    });
    extra.postMessage({ type: "run", module, memory, tid, arg: startArg });
    return tid;
  };

  const terminate = () => {
    if (terminated) return;
    terminated = true;
    idleWorkers.length = 0;
    for (const w of allWorkers.splice(0)) {
      try {
        if (typeof w.terminate === "function") w.terminate();
      } catch {
        // Ignore teardown errors.
      }
    }
  };

  let instance;
  try {
    const imports = wasiImports(memory, spawn, { onWrite: opts.onWrite });
    instance = await WebAssembly.instantiate(module, imports);
    if (typeof instance.exports._initialize === "function") {
      instance.exports._initialize();
    }
  } catch (err) {
    terminate();
    throw err;
  }

  const exportsWithMemory = instance.exports.memory
    ? instance.exports
    : Object.freeze({ ...instance.exports, memory });

  return {
    instance,
    exports: exportsWithMemory,
    memory,
    threads: targetThreads,
    isThreaded: true,
    terminate,
  };
}
