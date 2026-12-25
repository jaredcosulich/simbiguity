// Low-priority idle prefetch of the shared 3D frame-encoder WASM module so
// visitors opening any 3D demo from the gallery hit the browser cache.

import { preferSimd, wasmUrlFor } from "../engines/wasm-url.js";

/**
 * Schedules a low-priority prefetch of `simbiguity_frame_wasm` (selecting the
 * `.simd.wasm` variant when WebAssembly SIMD is supported) once the page is idle.
 *
 * @param {{
 *   fetchFn?: typeof fetch,
 *   scheduleFn?: (cb: () => void) => void,
 *   baseUrl?: URL | string,
 *   simd?: boolean,
 * }} [options]
 * @returns {boolean} `true` if a prefetch callback was scheduled, `false` otherwise.
 */
export function scheduleFrameHostPrefetch({
  fetchFn = typeof fetch === "function" ? fetch : null,
  scheduleFn = null,
  baseUrl = new URL("../../pkg/simbiguity_frame_wasm.wasm", import.meta.url),
  simd = preferSimd(),
} = {}) {
  if (typeof fetchFn !== "function") return false;
  const run = () => {
    try {
      const url = wasmUrlFor(baseUrl, simd);
      Promise.resolve(fetchFn(url, { priority: "low" })).catch(() => {});
    } catch {
      // Best-effort cache warm-up; ignore environment or offline errors.
    }
  };
  if (typeof scheduleFn === "function") {
    scheduleFn(run);
  } else if (typeof window !== "undefined" && typeof window.requestIdleCallback === "function") {
    window.requestIdleCallback(run, { timeout: 2500 });
  } else {
    setTimeout(run, 400);
  }
  return true;
}
