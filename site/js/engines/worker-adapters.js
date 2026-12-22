// worker-adapters.js — thin adapter registry dispatching each simbiguity demo
// WASM bridge inside `sim-worker.js`, plus the generic `raw` bridge adapter.

import { createFirefliesAdapter } from "./worker-adapter-fireflies.js";
import { createFluidsAdapter } from "./worker-adapter-fluids.js";
import { createForestAdapter } from "./worker-adapter-forest.js";
import { createGaitsAdapter } from "./worker-adapter-gaits.js";
import { createLightningAdapter } from "./worker-adapter-lightning.js";
import { createQuakesAdapter } from "./worker-adapter-quakes.js";
import { createSeaAdapter } from "./worker-adapter-sea.js";
export { formatFingerprintHex, hashTextureBytes } from "./worker-adapter-shared.js";

/** Generic low-level WASM bridge adapter usable by any demo without custom code. */
function createRawAdapter(exports, pool, nowMs) {
  function readTyped(dtype, ptr, len) {
    const buf = exports.memory.buffer;
    if (dtype === "f32") return new Float32Array(buf, ptr, len);
    if (dtype === "f64") return new Float64Array(buf, ptr, len);
    if (dtype === "u32") return new Uint32Array(buf, ptr, len);
    if (dtype === "u8c") return new Uint8ClampedArray(buf, ptr, len);
    return new Uint8Array(buf, ptr, len);
  }

  return {
    handleCmd(op, args = {}, transfer) {
      if (op === "call") {
        const fn = exports[args.fn];
        if (typeof fn !== "function") throw new Error(`missing export "${args.fn}"`);
        const t0 = nowMs();
        const value = fn(...(args.args ?? []));
        return { value, stepMs: nowMs() - t0 };
      }
      if (op === "readView") {
        const ptr = typeof args.ptr === "number" ? args.ptr : exports[args.ptrFn](...(args.ptrArgs ?? []));
        const len = typeof args.len === "number" ? args.len : exports[args.lenFn](...(args.lenArgs ?? []));
        const view = len > 0 ? readTyped(args.dtype ?? "u8", ptr, len) : readTyped(args.dtype ?? "u8", 0, 0);
        const packed = pool.pack(args.channel ?? "view", view, transfer);
        return { buffers: { [args.channel ?? "view"]: packed } };
      }
      throw new Error(`raw worker: unknown cmd "${op}"`);
    },
    applyInput() { return false; },
    encodeOnly() { return { empty: true }; },
    loopStep(loopArgs, transfer) {
      if (!loopArgs?.stepFn) return { done: true };
      const t0 = nowMs();
      const stepResult = exports[loopArgs.stepFn](...(loopArgs.stepArgs ?? []));
      const stepMs = nowMs() - t0;
      const buffers = {};
      let encodeMs = 0;
      if (loopArgs.encodeFn) {
        const te = nowMs();
        const len = exports[loopArgs.encodeFn](...(loopArgs.encodeArgs ?? []));
        encodeMs = nowMs() - te;
        if (loopArgs.ptrFn && len > 0) {
          const ptr = exports[loopArgs.ptrFn](...(loopArgs.ptrArgs ?? []));
          const view = readTyped(loopArgs.dtype ?? "u32", ptr, len);
          buffers.commands = pool.pack("commands", view, transfer);
        }
      }
      return { state: { buffers, stepResult, stepMs, encodeMs }, done: false };
    },
    dispose() {},
  };
}

/** Instantiates the named worker adapter over checked WASM `exports`. */
export function createWorkerAdapter(adapterName, exports, pool, nowMs = () => performance.now()) {
  switch (adapterName) {
    case "forest": return createForestAdapter(exports, pool, nowMs);
    case "quakes": return createQuakesAdapter(exports, pool, nowMs);
    case "fireflies": return createFirefliesAdapter(exports, pool, nowMs);
    case "fluids": return createFluidsAdapter(exports, pool, nowMs);
    case "gaits": return createGaitsAdapter(exports, pool, nowMs);
    case "lightning": return createLightningAdapter(exports, pool, nowMs);
    case "sea": return createSeaAdapter(exports, pool, nowMs);
    case "raw":
    default:
      return createRawAdapter(exports, pool, nowMs);
  }
}
