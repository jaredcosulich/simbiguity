// sim-worker.js — generic Web Worker host shared by all simbiguity demos.
//
// Loads the same bridge `.wasm` the main thread uses (respecting SIMD choice),
// runs a fixed-step simulation loop off the main thread, and posts state +
// draw-command buffers back via ping-pong transferable `ArrayBuffer`s (zero
// copies). Also exports `createSimWorkerHost` so unit and parity tests can
// drive the exact worker host protocol in Node without a browser.

import { checkBridge, instantiate } from "./bridge.js";
import { initializeWorkerSession } from "./sim-worker-init.js";
import { createWorkerLoopController } from "./sim-worker-loop.js";
import { TransferPool, collectTransferables } from "./worker-protocol.js";

async function defaultLoadExports(msg) {
  const source = msg.wasmModule ?? msg.wasmBytes ?? msg.wasmUrl;
  const instance = await instantiate(source, {
    simd: msg.simd,
    threads: msg.threads,
    mtDisabled: msg.mtDisabled,
  });
  if (msg.spec) checkBridge(instance.exports, msg.spec);
  return {
    exports: instance.exports,
    isThreaded: Boolean(instance.isThreaded),
    threads: instance.threads ?? 1,
    terminate: typeof instance.terminate === "function" ? instance.terminate : null,
  };
}

/**
 * Creates a generic simulation worker host bound to a `postMessage(msg, transfer)`
 * transport. Handles `init`, `cmd`, `input`, `startLoop`, `stopLoop`, `frameAck`,
 * `recycle`, `stats`, and `dispose` messages.
 */
export function createSimWorkerHost({
  postMessage,
  loadExports = defaultLoadExports,
  nowMs = () => performance.now(),
  setTimer = (fn, ms) => setTimeout(fn, ms),
  clearTimer = (id) => clearTimeout(id),
} = {}) {
  const pool = new TransferPool(4);
  let adapter = null;
  let engineName = null;
  let adapterName = "raw";
  let abiVersion = 0;
  let activeThreads = 1;
  let isThreaded = false;
  let mtReason = null;
  let terminateThreads = null;
  let cmdChain = Promise.resolve();

  const loop = createWorkerLoopController({
    pool,
    postMessage,
    nowMs,
    setTimer,
    clearTimer,
    getAdapter: () => adapter,
  });

  async function processMessage(msg) {
    if (!msg || typeof msg !== "object") return;
    const { type, id } = msg;

    if (type === "recycle") {
      pool.recycle(msg.buffers);
      return;
    }
    if (type === "frameAck") {
      loop.onFrameAck(msg);
      return;
    }
    if (type === "input") {
      loop.onInput(msg);
      return;
    }
    if (type === "startLoop") {
      loop.start(msg);
      if (id !== undefined) postMessage({ type: "ack", id, ok: true, result: { running: true } });
      return;
    }
    if (type === "stopLoop") {
      loop.stop();
      if (id !== undefined) postMessage({ type: "ack", id, ok: true, result: { running: false } });
      return;
    }
    if (type === "stats") {
      postMessage({
        type: "ack",
        id,
        ok: true,
        result: {
          engine: engineName,
          adapter: adapterName,
          abiVersion,
          threads: activeThreads,
          isThreaded,
          mtReason,
          crossOriginIsolated: Boolean(globalThis.crossOriginIsolated),
          ...loop.snapshotStats(),
          pool: pool.stats(),
        },
      });
      return;
    }
    if (type === "init") {
      try {
        loop.stop();
        if (adapter) adapter.dispose();
        if (terminateThreads) {
          terminateThreads();
          terminateThreads = null;
        }
        const session = await initializeWorkerSession({ msg, loadExports, pool, nowMs });
        adapter = session.adapter;
        engineName = session.engineName;
        adapterName = session.adapterName;
        abiVersion = session.abiVersion;
        activeThreads = session.activeThreads;
        isThreaded = session.isThreaded;
        mtReason = session.mtReason;
        terminateThreads = session.terminateThreads;
        postMessage({ type: "ack", id, ok: true, result: session.ackResult });
      } catch (err) {
        postMessage({ type: "ack", id, ok: false, error: err?.message ?? String(err) });
      }
      return;
    }
    if (type === "cmd") {
      try {
        if (!adapter) throw new Error("worker not initialized");
        const transfer = [];
        const result = adapter.handleCmd(msg.op, msg.args ?? {}, transfer);
        loop.recordCmdTiming(result);
        const xfer = collectTransferables(transfer);
        postMessage({ type: "ack", id, ok: true, result, pool: pool.stats() }, xfer);
      } catch (err) {
        postMessage({ type: "ack", id, ok: false, error: err?.message ?? String(err) });
      }
      return;
    }
    if (type === "dispose") {
      loop.stop();
      if (adapter) {
        adapter.dispose();
        adapter = null;
      }
      if (terminateThreads) {
        terminateThreads();
        terminateThreads = null;
      }
      if (id !== undefined) postMessage({ type: "ack", id, ok: true, result: { disposed: true } });
    }
  }

  return {
    handleMessage(msg) {
      // Buffer recycles and frame acks bypass the command queue so backpressure
      // clears immediately without waiting on pending RPCs.
      if (msg && (msg.type === "recycle" || msg.type === "frameAck" || msg.type === "stopLoop")) {
        void processMessage(msg);
        return Promise.resolve();
      }
      cmdChain = cmdChain.then(() => processMessage(msg));
      return cmdChain;
    },
    pool,
  };
}

// Automatically wire up when executed inside a browser Dedicated Web Worker.
if (
  typeof globalThis.DedicatedWorkerGlobalScope !== "undefined"
  && globalThis.self instanceof globalThis.DedicatedWorkerGlobalScope
) {
  const host = createSimWorkerHost({
    postMessage: (msg, transfer) => globalThis.self.postMessage(msg, transfer),
  });
  globalThis.self.addEventListener("message", (ev) => {
    void host.handleMessage(ev.data);
  });
}
