// sim-worker-init.js — WASM bridge loading, thread-count negotiation, and
// adapter setup for `sim-worker.js` `init` messages.

import { mtDisabledReason, recommendedThreads } from "./wasm-threads.js";
import { createWorkerAdapter } from "./worker-adapters.js";

/**
 * Loads the bridge exports for a `sim-worker` `init` message, configures its
 * thread pool when threaded WASM is active, and constructs the requested
 * adapter.
 */
export async function initializeWorkerSession({ msg, loadExports, pool, nowMs }) {
  const loaded = await loadExports(msg);
  const exports = loaded && typeof loaded === "object" && "exports" in loaded ? loaded.exports : loaded;
  const isThreaded = Boolean(loaded && typeof loaded === "object" && loaded.isThreaded);
  const terminateThreads =
    loaded && typeof loaded === "object" && typeof loaded.terminate === "function"
      ? loaded.terminate
      : null;
  const engineName = msg.engine ?? msg.spec?.engine ?? null;
  const adapterName = msg.adapter ?? "raw";
  const verFn = engineName ? exports[`${engineName}_abi_version`] : null;
  const abiVersion = typeof verFn === "function" ? (verFn() >>> 0) : 0;

  let activeThreads = 1;
  if (msg.threads && isThreaded && engineName) {
    const setThreadsFn = exports[`${engineName}_set_threads`];
    if (typeof setThreadsFn === "function") {
      const want =
        typeof msg.threads === "number" && msg.threads > 0
          ? msg.threads
          : (loaded.threads ?? recommendedThreads());
      activeThreads = setThreadsFn(want >>> 0) >>> 0;
    }
  }
  const mtReason = activeThreads > 1 ? null : mtDisabledReason({ mtDisabled: msg.mtDisabled });
  const adapter = createWorkerAdapter(adapterName, exports, pool, nowMs);

  return {
    adapter,
    engineName,
    adapterName,
    abiVersion,
    activeThreads,
    isThreaded,
    mtReason,
    terminateThreads,
    ackResult: {
      engine: engineName,
      adapter: adapterName,
      abiVersion,
      simd: Boolean(msg.simd),
      threads: activeThreads,
      isThreaded,
      mtReason,
      crossOriginIsolated: Boolean(globalThis.crossOriginIsolated),
    },
  };
}
