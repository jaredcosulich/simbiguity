// wasm-url.js — minimal dependency-free helpers for choosing `.simd.wasm`
// versus scalar `.wasm` URLs. Shared by `bridge.js` and `early-start.js`.

/**
 * Minimal valid WebAssembly module containing one `v128.const` instruction.
 * `WebAssembly.validate(SIMD_PROBE)` returns `true` iff the engine supports
 * baseline WebAssembly 128-bit SIMD (`simd128`).
 */
const SIMD_PROBE = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7b,
  0x03, 0x02, 0x01, 0x00,
  0x0a, 0x16, 0x01, 0x14, 0x00,
  0xfd, 0x0c, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
  0x0b,
]);

let cachedSimdSupport;

/**
 * Reports whether this JavaScript runtime supports WebAssembly SIMD (`simd128`),
 * tested via `WebAssembly.validate` on `SIMD_PROBE`.
 */
export function supportsSimd() {
  if (cachedSimdSupport === undefined) {
    cachedSimdSupport =
      typeof WebAssembly === "object" &&
      typeof WebAssembly.validate === "function" &&
      WebAssembly.validate(SIMD_PROBE);
  }
  return cachedSimdSupport;
}

/**
 * Whether to prefer the `.simd.wasm` build for URL loads: respects an explicit
 * `?simd=0` / `?simd=1` query override in browsers, otherwise `supportsSimd()`.
 */
export function preferSimd() {
  try {
    const search = globalThis.location?.search;
    if (typeof search === "string" && search.length > 1) {
      const params = new URLSearchParams(search);
      if (params.get("simd") === "0") return false;
      if (params.get("simd") === "1") return supportsSimd();
    }
  } catch {
    // Non-browser environment or restricted location access.
  }
  return supportsSimd();
}

/**
 * Rewrites a `.wasm` URL to its `.simd.wasm` sibling when `useSimd` is true,
 * leaving `.simd.wasm` URLs and non-`.wasm` paths unchanged.
 * @param {string | URL} source
 * @param {boolean} [useSimd]
 * @returns {string | URL}
 */
export function wasmUrlFor(source, useSimd = preferSimd()) {
  if (!useSimd) return source;
  if (source instanceof URL) {
    if (source.pathname.endsWith(".wasm") && !source.pathname.endsWith(".simd.wasm")) {
      const next = new URL(source.href);
      next.pathname = `${source.pathname.slice(0, -5)}.simd.wasm`;
      return next;
    }
    return source;
  }
  if (typeof source === "string") {
    const match = source.match(/^([^?#]*?)(\.wasm)([?#].*)?$/);
    if (match && !match[1].endsWith(".simd")) {
      return `${match[1]}.simd.wasm${match[3] ?? ""}`;
    }
  }
  return source;
}
