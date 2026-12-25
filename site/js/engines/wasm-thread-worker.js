// wasm-thread-worker.js — dedicated Web Worker executing a single spawned
// `wasm32-wasip1-threads` thread via `wasi_thread_start(tid, arg)`.
//
// Each worker instantiates the shared `WebAssembly.Module` against the owning
// bridge's shared `WebAssembly.Memory` (giving it its own `__stack_pointer`
// global) and never calls `_initialize`.

import { wasiImports } from "./wasm-threads.js";

let cachedInstance = null;
let cachedModule = null;
let cachedMemory = null;

async function ensureInstance(module, memory) {
  if (cachedInstance && cachedModule === module && cachedMemory === memory) {
    return cachedInstance;
  }
  const imports = wasiImports(memory, () => -1);
  cachedInstance = await WebAssembly.instantiate(module, imports);
  cachedModule = module;
  cachedMemory = memory;
  return cachedInstance;
}

async function handleMessage(msg, post) {
  if (!msg || typeof msg !== "object") return;
  try {
    if (msg.type === "init") {
      await ensureInstance(msg.module, msg.memory);
      post({ type: "ready" });
      return;
    }
    if (msg.type === "start") {
      if (!cachedInstance) throw new Error("wasm thread worker not initialized");
      cachedInstance.exports.wasi_thread_start(msg.tid, msg.arg);
      post({ type: "done", tid: msg.tid });
      return;
    }
    if (msg.type === "run") {
      const inst = await ensureInstance(msg.module, msg.memory);
      inst.exports.wasi_thread_start(msg.tid, msg.arg);
      post({ type: "done", tid: msg.tid });
    }
  } catch (err) {
    post({ type: "error", tid: msg.tid ?? 0, error: err?.message ?? String(err) });
  }
}

if (typeof globalThis.self !== "undefined" && typeof globalThis.self.postMessage === "function") {
  globalThis.self.addEventListener("message", (ev) => {
    void handleMessage(ev.data, (payload) => globalThis.self.postMessage(payload));
  });
}
