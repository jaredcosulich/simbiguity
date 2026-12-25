// wasm-threads-env.js — pure environment detection, thread-count policy,
// `.mt.wasm` URL rewriting, and `WasmExit` error type for `wasm-threads.js`.

/** Default initial shared linear memory size (256 pages = 16 MiB). */
export const DEFAULT_INITIAL_PAGES = 256;

/** Default maximum shared linear memory size (16384 pages = 1 GiB, matching `--max-memory`). */
export const DEFAULT_MAX_PAGES = 16384;

/** Maximum worker threads requested by default (`min(hardwareConcurrency, 8)`). */
export const MAX_AUTO_THREADS = 8;

/** Thrown by `wasi_snapshot_preview1.proc_exit`. */
export class WasmExit extends Error {
  /** @param {number} code */
  constructor(code) {
    super(`wasm exited with code ${code}`);
    this.name = "WasmExit";
    this.code = code;
  }
}

/**
 * Checks whether `?mt=0` (or `#...&mt=0`) explicitly disables multithreading.
 * @param {string} [search]
 * @param {string} [hash]
 */
export function isMtDisabled(
  search = globalThis.location?.search ?? "",
  hash = globalThis.location?.hash ?? "",
) {
  try {
    if (typeof search === "string" && search.length > 1) {
      const q = new URLSearchParams(search).get("mt");
      if (q === "0" || q === "false") return true;
    }
    if (typeof hash === "string" && hash.length > 1) {
      const h = new URLSearchParams(hash.replace(/^#/, "")).get("mt");
      if (h === "0" || h === "false") return true;
    }
  } catch {
    // Restricted location access.
  }
  return false;
}

/**
 * Returns `null` when multithreaded WASM can run in the current context, or a
 * short human-readable reason explaining why execution stays single-threaded.
 * @param {{
 *   crossOriginIsolated?: boolean,
 *   hasSharedArrayBuffer?: boolean,
 *   isMainThread?: boolean,
 *   hardwareConcurrency?: number,
 *   mtDisabled?: boolean,
 *   search?: string,
 *   hash?: string,
 * }} [env]
 */
export function mtDisabledReason(env = {}) {
  const mtOff = env.mtDisabled !== undefined
    ? Boolean(env.mtDisabled)
    : isMtDisabled(env.search, env.hash);
  if (mtOff) return "disabled via ?mt=0";

  const isolated = env.crossOriginIsolated !== undefined
    ? Boolean(env.crossOriginIsolated)
    : Boolean(globalThis.crossOriginIsolated);
  if (!isolated) return "page not cross-origin isolated";

  const hasSab = env.hasSharedArrayBuffer !== undefined
    ? Boolean(env.hasSharedArrayBuffer)
    : typeof globalThis.SharedArrayBuffer === "function";
  if (!hasSab) return "SharedArrayBuffer unavailable";

  const isMain = env.isMainThread !== undefined
    ? Boolean(env.isMainThread)
    : (typeof globalThis.window !== "undefined" && typeof globalThis.document !== "undefined");
  if (isMain) return "main thread cannot block on atomics";

  const cores = env.hardwareConcurrency !== undefined
    ? Number(env.hardwareConcurrency)
    : Number(globalThis.navigator?.hardwareConcurrency ?? 1);
  if (!Number.isFinite(cores) || cores <= 1) return "single-core device";

  return null;
}

/**
 * Reports whether the current runtime can instantiate and run `.mt.wasm`
 * bridges: cross-origin isolated, `SharedArrayBuffer` present, off the browser
 * main thread, more than 1 logical core, and `?mt=0` not set.
 */
export function canUseThreads(env = {}) {
  return mtDisabledReason(env) === null;
}

/** Recommended thread count (`min(hardwareConcurrency, MAX_AUTO_THREADS)`). */
export function recommendedThreads(hardwareConcurrency = globalThis.navigator?.hardwareConcurrency ?? 1) {
  const n = Number(hardwareConcurrency);
  if (!Number.isFinite(n) || n < 1) return 1;
  return Math.max(1, Math.min(Math.floor(n), MAX_AUTO_THREADS));
}

/**
 * Rewrites a `.wasm` or `.simd.wasm` URL/string to its sibling `.mt.wasm`
 * build while preserving query strings and hashes.
 * @param {string | URL} source
 * @returns {string | URL}
 */
export function mtWasmUrlFor(source) {
  if (source instanceof URL) {
    if (source.pathname.endsWith(".mt.wasm")) return source;
    if (source.pathname.endsWith(".simd.wasm")) {
      const next = new URL(source.href);
      next.pathname = `${source.pathname.slice(0, -10)}.mt.wasm`;
      return next;
    }
    if (source.pathname.endsWith(".wasm")) {
      const next = new URL(source.href);
      next.pathname = `${source.pathname.slice(0, -5)}.mt.wasm`;
      return next;
    }
    return source;
  }
  if (typeof source === "string") {
    const match = source.match(/^([^?#]*?)(\.simd)?(\.wasm)([?#].*)?$/);
    if (match && !match[1].endsWith(".mt")) {
      return `${match[1]}.mt.wasm${match[4] ?? ""}`;
    }
  }
  return source;
}
