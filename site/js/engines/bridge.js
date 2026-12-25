// bridge.js — the one loader every simbiguity engine module shares.
//
// Each engine is compiled to its own `.wasm` "bridge": a flat list of plain
// functions over numbers, with no JavaScript glue generated for it. This file
// is the small, hand-written piece that turns such a file into something safe
// to call:
//
//   1. instantiate it (from a URL, bytes or a compiled module);
//   2. ask it which browser API version it speaks (`<engine>_abi_version`)
//      and refuse to continue, with a readable message, if this copy of the
//      JavaScript does not speak the same one;
//   3. check that every export the engine module expects is really there;
//   4. hand back small helpers for the conventions all bridges share:
//      negative return codes, `<engine>_last_error_ptr/len` messages, and
//      typed-array views into linear memory.
//
// No simulation logic lives here (or in any engine module): the numbers come
// from Rust. See site/docs/browser-api.md for the conventions in full.

import { takeEarlyModule } from "../early-start.js";
import {
  canUseThreads,
  instantiateThreaded,
  isMtDisabled,
  mtDisabledReason,
  mtWasmUrlFor,
  recommendedThreads,
} from "./wasm-threads.js";
import { preferSimd, supportsSimd, wasmUrlFor } from "./wasm-url.js";
import {
  SimWorkerClient,
  createWorkerBridge,
  preferWorker,
  supportsWorker,
} from "./worker-client.js";

export {
  canUseThreads,
  isMtDisabled,
  mtDisabledReason,
  mtWasmUrlFor,
  preferSimd,
  recommendedThreads,
  supportsSimd,
  wasmUrlFor,
};

/** Thrown when a bridge call returns a negative status code. */
export class BridgeError extends Error {
  /**
   * @param {string} engine which bridge failed, such as "physics"
   * @param {number} code the negative status code it returned
   * @param {string} message the bridge's own explanation
   */
  constructor(engine, code, message) {
    super(`${engine}: ${message} (code ${code})`);
    this.name = "BridgeError";
    this.engine = engine;
    this.code = code;
  }
}

/**
 * Thrown at load time when a `.wasm` file and its JavaScript module come from
 * different releases, or the file is not the bridge the module expects.
 */
export class BridgeVersionError extends Error {
  constructor(message) {
    super(message);
    this.name = "BridgeVersionError";
  }
}

async function instantiateResponse(response) {
  if (WebAssembly.instantiateStreaming) {
    try {
      return (await WebAssembly.instantiateStreaming(response.clone(), {})).instance;
    } catch {
      // Some servers send .wasm without `application/wasm`; fall back.
    }
  }
  return (await WebAssembly.instantiate(await response.arrayBuffer(), {})).instance;
}

async function compileResponse(response) {
  if (WebAssembly.compileStreaming) {
    try {
      return await WebAssembly.compileStreaming(response.clone());
    } catch {
      // Some servers send .wasm without `application/wasm`; fall back.
    }
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

/**
 * Instantiates a bridge from a URL (string or URL), bytes (ArrayBuffer or
 * typed array) or an already compiled `WebAssembly.Module`. Bridges import
 * nothing: the engines need no host functions (except `.mt.wasm` builds, which
 * use the minimal WASI threads host in `wasm-threads.js`).
 *
 * When given a URL:
 * - if `options.threads` is truthy and `canUseThreads()` holds, tries the
 *   sibling `.mt.wasm` first, falling back cleanly to `.simd.wasm`, then scalar;
 * - otherwise, when SIMD is available (and not disabled via `options.simd` or
 *   `?simd=0`), tries `.simd.wasm`, then falls back to scalar `.wasm`.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{
 *   simd?: boolean,
 *   threads?: boolean | number,
 *   mtDisabled?: boolean,
 *   threadEnv?: object,
 *   threadHostOptions?: object,
 * }} [options]
 * @returns {Promise<WebAssembly.Instance | { exports: WebAssembly.Exports, isThreaded: boolean, threads: number, terminate: () => void }>}
 */
export async function instantiate(source, options = {}) {
  if (source instanceof WebAssembly.Module) return WebAssembly.instantiate(source, {});
  if (typeof source === "string" || source instanceof URL) {
    const wantThreads = Boolean(options.threads);
    const threadEnv = options.threadEnv ?? (options.mtDisabled !== undefined ? { mtDisabled: options.mtDisabled } : undefined);
    const tryThreads = wantThreads && canUseThreads(threadEnv);
    if (tryThreads) {
      const mtSource = mtWasmUrlFor(source);
      if (mtSource !== source || String(mtSource).includes(".mt.wasm")) {
        try {
          const mtResponse = await fetch(mtSource);
          if (mtResponse.ok) {
            const mtModule = await compileResponse(mtResponse);
            const threadCount = typeof options.threads === "number" && options.threads > 0
              ? options.threads
              : recommendedThreads(threadEnv?.hardwareConcurrency);
            return await instantiateThreaded(mtModule, threadCount, options.threadHostOptions);
          }
        } catch {
          // Fall through to SIMD / scalar build.
        }
      }
    }
    if (!tryThreads && (options.simd === undefined || options.simd === preferSimd())) {
      const early = takeEarlyModule(source);
      if (early) {
        try {
          const mod = await early;
          return await WebAssembly.instantiate(mod, {});
        } catch {
          // Early compile failed; fall through to standard fetch + streaming instantiate.
        }
      }
    }
    const useSimd = options.simd ?? preferSimd();
    const simdSource = wasmUrlFor(source, useSimd);
    if (simdSource !== source) {
      try {
        const simdResponse = await fetch(simdSource);
        if (simdResponse.ok) return await instantiateResponse(simdResponse);
      } catch {
        // Fall through to scalar build.
      }
    }
    const response = await fetch(source);
    if (!response.ok) throw new Error(`could not fetch ${source}: HTTP ${response.status}`);
    return await instantiateResponse(response);
  }
  return (await WebAssembly.instantiate(source, {})).instance;
}

/**
 * Checks raw exports against what an engine module expects: the version
 * export exists and matches, and every named export is a function. Throws a
 * `BridgeVersionError` whose message says what to do about it.
 * @param {WebAssembly.Exports} exports
 * @param {{ engine: string, abiVersion: number, exports: readonly string[], file?: string }} spec
 */
export function checkBridge(exports, spec) {
  const { engine, abiVersion } = spec;
  const file = spec.file ?? `simbiguity_${engine}_wasm.wasm`;
  const versionFn = exports[`${engine}_abi_version`];
  if (typeof versionFn !== "function") {
    throw new BridgeVersionError(
      `${file} is not a simbiguity ${engine} bridge, or it predates browser API versions ` +
        `(it has no ${engine}_abi_version export). Use the .wasm from the same release as ${engine}.js.`,
    );
  }
  const found = versionFn() >>> 0;
  if (found !== abiVersion) {
    throw new BridgeVersionError(
      `${file} speaks ${engine} browser API version ${found}, but this ${engine}.js speaks version ` +
        `${abiVersion}. Download both files from the same release.`,
    );
  }
  const missing = spec.exports.filter((name) => typeof exports[name] !== "function");
  if (missing.length > 0) {
    throw new BridgeVersionError(
      `${file} reports version ${found} but is missing ${missing.length} export(s): ` +
        `${missing.slice(0, 5).join(", ")}${missing.length > 5 ? ", …" : ""}.`,
    );
  }
}

/**
 * The helpers every engine module builds on, for already-checked exports.
 * Views are made fresh on each call because linear memory can grow, which
 * detaches any view made before it grew.
 */
export class Bridge {
  /**
   * @param {WebAssembly.Exports} exports raw exports (already checked)
   * @param {string} engine the export prefix, such as "physics"
   */
  constructor(exports, engine) {
    this.exports = exports;
    this.engine = engine;
    this.utf8 = new TextDecoder();
    /** Throws a `BridgeError` for a negative code, otherwise returns it. */
    this.check = (code) => {
      if (code < 0) throw new BridgeError(engine, code, this.lastError());
      return code;
    };
  }

  /** The bridge's browser API version. */
  get abiVersion() {
    return this.exports[`${this.engine}_abi_version`]() >>> 0;
  }

  /** The message behind the most recent negative status code. */
  lastError() {
    const w = this.exports;
    const fnPtr = w[`${this.engine}_last_error_ptr`];
    const fnLen = w[`${this.engine}_last_error_len`];
    if (typeof fnPtr !== "function" || typeof fnLen !== "function") return "unknown error";
    return this.string(fnPtr(), fnLen());
  }

  /** Decodes `len` bytes of UTF-8 at `ptr` (safe on both ArrayBuffer and SharedArrayBuffer). */
  string(ptr, len) {
    return this.utf8.decode(new Uint8Array(this.exports.memory.buffer, ptr, len).slice());
  }

  /** A `Float32Array` view of `len` floats at `ptr` (valid until memory grows). */
  f32(ptr, len) {
    return new Float32Array(this.exports.memory.buffer, ptr, len);
  }

  /** A `Float64Array` view of `len` doubles at `ptr`. */
  f64(ptr, len) {
    return new Float64Array(this.exports.memory.buffer, ptr, len);
  }

  /** A `Uint32Array` view of `len` words at `ptr`. */
  u32(ptr, len) {
    return new Uint32Array(this.exports.memory.buffer, ptr, len);
  }

  /** A `Uint8Array` view of `len` bytes at `ptr`. */
  u8(ptr, len) {
    return new Uint8Array(this.exports.memory.buffer, ptr, len);
  }
}

/**
 * Instantiates and checks a bridge, returning its `Bridge` helpers — or, when
 * `options.worker` is true and Web Workers are supported (or `workerInstance`
 * is injected), spawns a dedicated simulation worker running the same `.wasm`
 * off the main thread.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ engine: string, abiVersion: number, exports: readonly string[], file?: string }} spec
 * @param {{ simd?: boolean, worker?: boolean, adapter?: string, workerInstance?: object }} [options]
 */
export async function loadBridge(source, spec, options = {}) {
  const useWorker = Boolean(options?.worker) && (Boolean(options?.workerInstance) || supportsWorker());
  if (useWorker) {
    const client = await createWorkerBridge(source, spec, {
      ...options,
      simd: options.simd ?? preferSimd(),
      threads: options.threads ?? false,
      mtDisabled: options.mtDisabled ?? isMtDisabled(),
    });
    return {
      isWorker: true,
      engine: spec.engine,
      abiVersion: client.abiVersion,
      threads: client.threads,
      isThreaded: client.isThreaded,
      mtReason: client.mtReason,
      client,
      call: (fn, ...args) => client.cmd("call", { fn, args }).then((r) => r.value),
      readView: (opts) => client.cmd("readView", opts),
      startLoop: (opts) => client.startLoop(opts),
      stopLoop: () => client.stopLoop(),
      sendInput: (input, opts) => client.sendInput(input, opts),
      sample: (nowMs, opts) => client.sample(nowMs, opts),
      flushGpuAssets: (exec) => client.flushGpuAssets(exec),
      terminate: () => client.terminate(),
    };
  }
  const instance = await instantiate(source, options);
  checkBridge(instance.exports, spec);
  return new Bridge(instance.exports, spec.engine);
}

/**
 * Wraps already-instantiated exports (for callers that instantiate
 * themselves, such as tests or a worker) after the same checks.
 */
export function bridgeFromExports(exports, spec) {
  checkBridge(exports, spec);
  return new Bridge(exports, spec.engine);
}

export {
  SimWorkerClient,
  createWorkerBridge,
  preferWorker,
  supportsWorker,
};
export {
  TransferPool,
  WorkerStateBuffer,
  interpolateCommandBuffer,
  interpolateNumericFields,
} from "./worker-protocol.js";

export {
  awaitExecutorIdle,
  describeRendererBackend,
  exposeRendererBackend,
  isSoftwareExecutor,
  parseRendererOverride,
  pickExecutor,
  prewarmProgram,
} from "../renderer-select.js";
