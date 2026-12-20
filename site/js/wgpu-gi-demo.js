// wgpu-gi-demo.js — Shared demo helpers for reading WebGPU GI URL flags,
// uploading/refitting WGPT/WGRF trace scenes, settling initial GI frames,
// and formatting live GI backend readouts across interior demos.

import { isSoftwareExecutor } from "./renderer-select.js";

/** Parses `gi=probes` and `giFrames=<1..256>` from query string and URL hash. */
export function readGiOptsFromLocation(search = "", hash = "") {
  const merged = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams(String(hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const raw = Number(merged.get("giFrames"));
  return {
    forceProbes: merged.get("gi") === "probes",
    giFrames: Number.isFinite(raw) && raw > 0 ? Math.min(256, Math.round(raw)) : null,
  };
}

/** Returns `true` when `exec` is a WebGPU executor with live RT GI enabled for this URL/state. */
export function shouldUseRtGi(exec, options = {}) {
  if (exec?.backend !== "webgpu" || typeof exec.uploadTraceScene !== "function") {
    return false;
  }
  if (options.enabled === false) return false;
  const loc = options.location ?? globalThis.location;
  const { forceProbes } = readGiOptsFromLocation(loc?.search, loc?.hash);
  return !forceProbes;
}

/**
 * Synchronizes a demo's packed triangle BVH (`WGPT` full or `WGRF` refit) with
 * a WebGPU executor, respecting `?gi=probes` and optional `enabled` overrides.
 * Prefers pre-packed worker bytes (`options.traceBytes`) or zero-copy WASM
 * linear-memory views (`packTraceSceneView` / `refitTraceSceneView`) when the
 * executor can upload synchronously without an intermediate JS copy.
 */
export async function syncDemoRtGi(exec, view, mode = "full", options = {}) {
  if (exec?.backend !== "webgpu" || typeof exec.uploadTraceScene !== "function") {
    return false;
  }
  const loc = options.location ?? globalThis.location;
  const { forceProbes } = readGiOptsFromLocation(loc?.search, loc?.hash);
  if (forceProbes || options.enabled === false) {
    exec.setRtGiEnabled?.(false);
    if (forceProbes && typeof view?.bakeProbes === "function") {
      await view.bakeProbes();
    }
    return false;
  }
  exec.setRtGiEnabled?.(true);
  if (options.traceBytes && options.traceBytes.byteLength >= 80) {
    await exec.uploadTraceScene(options.traceBytes);
    return true;
  }
  const useRefit = mode === "refit";
  const hasZeroCopyView = useRefit
    ? typeof view.refitTraceSceneView === "function"
    : typeof view.packTraceSceneView === "function";
  if (hasZeroCopyView && typeof exec.ensureGiEngine === "function") {
    await exec.ensureGiEngine();
    const viewBytes = useRefit ? view.refitTraceSceneView() : view.packTraceSceneView();
    if (viewBytes && viewBytes.byteLength >= 80) {
      await exec.uploadTraceScene(viewBytes);
      return true;
    }
    return false;
  }
  const bytes =
    useRefit && typeof view.refitTraceScene === "function"
      ? await view.refitTraceScene()
      : await view.packTraceScene();
  if (bytes && bytes.byteLength >= 80) {
    await exec.uploadTraceScene(bytes);
    return true;
  }
  return false;
}

/** Returns `true` when the URL explicitly requests blocking GI convergence via `#giFrames=N`. */
export function shouldBlockOnGiSettle(location = globalThis.location) {
  return readGiOptsFromLocation(location?.search, location?.hash).giFrames !== null;
}

/**
 * Runs initial ReSTIR GI / SVGF temporal convergence frames when WebGPU RT GI
 * is active, honoring `#giFrames=N` overrides and software-adapter defaults.
 */
export async function settleDemoRtGi(exec, stepFn, options = {}) {
  if (!exec?.isRtGiFrameActive?.() || options.skip) return 0;
  const loc = options.location ?? globalThis.location;
  const { giFrames } = readGiOptsFromLocation(loc?.search, loc?.hash);
  const softwareFrames = options.softwareFrames ?? 6;
  const hardwareFrames = options.hardwareFrames ?? 16;
  const startAt = options.alreadyRendered ? 1 : 0;
  const total = giFrames ?? (isSoftwareExecutor(exec) ? softwareFrames : hardwareFrames);
  let ran = 0;
  for (let i = startAt; i < total; i++) {
    await stepFn();
    ran += 1;
  }
  return ran;
}

/**
 * Runs ReSTIR GI / SVGF temporal convergence progressively at most one frame
 * per animation frame so the page becomes interactive right after the first
 * picture. Returns a cancellable handle `{ cancel, isActive, promise }`.
 */
export function settleDemoRtGiProgressive(exec, stepFn, options = {}) {
  const {
    skip = false,
    alreadyRendered = false,
    softwareFrames = 6,
    hardwareFrames = 16,
    location = globalThis.location,
    raf = typeof globalThis.requestAnimationFrame === "function"
      ? (fn) => globalThis.requestAnimationFrame(fn)
      : (fn) => setTimeout(() => fn(performance.now()), 0),
    cancelRaf = typeof globalThis.cancelAnimationFrame === "function"
      ? (id) => globalThis.cancelAnimationFrame(id)
      : (id) => clearTimeout(id),
    onProgress = null,
    onDone = null,
  } = options;

  if (!exec?.isRtGiFrameActive?.() || skip) {
    const result = { ran: 0, total: 0, cancelled: false };
    onDone?.(result);
    return { cancel() {}, isActive: () => false, promise: Promise.resolve(result) };
  }

  const { giFrames } = readGiOptsFromLocation(location?.search, location?.hash);
  const total = giFrames ?? (isSoftwareExecutor(exec) ? softwareFrames : hardwareFrames);
  const startAt = alreadyRendered ? 1 : 0;
  if (startAt >= total) {
    const result = { ran: 0, total, cancelled: false };
    onDone?.(result);
    return { cancel() {}, isActive: () => false, promise: Promise.resolve(result) };
  }

  let active = true;
  let cancelled = false;
  let ran = 0;
  let rafId = null;
  let resolvePromise;
  const promise = new Promise((resolve) => {
    resolvePromise = resolve;
  });

  function finish(wasCancelled) {
    if (!active) return;
    active = false;
    if (rafId !== null && rafId !== undefined) {
      cancelRaf(rafId);
      rafId = null;
    }
    const result = { ran, total, cancelled: wasCancelled };
    onDone?.(result);
    resolvePromise(result);
  }

  function tick() {
    rafId = null;
    if (cancelled || !active) return;
    if (!exec?.isRtGiFrameActive?.()) {
      finish(false);
      return;
    }
    Promise.resolve()
      .then(() => stepFn())
      .then(
        () => {
          if (cancelled || !active) return;
          ran += 1;
          onProgress?.({ ran, completed: startAt + ran, total });
          if (startAt + ran >= total) {
            finish(false);
          } else {
            rafId = raf(tick);
          }
        },
        () => {
          finish(true);
        },
      );
  }

  function cancel() {
    if (cancelled || !active) return;
    cancelled = true;
    finish(true);
  }

  rafId = raf(tick);
  return { cancel, isActive: () => active, promise };
}

/** Formats a concise human-readable GI backend readout string for demo HUDs. */
export function formatGiBackendLabel(exec) {
  if (exec?.backend === "webgpu" && exec.isRtGiFrameActive?.()) {
    const giMs = exec.lastGiGpuMs?.();
    return giMs != null ? `WebGPU ReSTIR GI (${giMs.toFixed(1)} ms)` : "WebGPU ReSTIR GI";
  }
  if (exec?.backend === "webgpu") return "WebGPU probes";
  return "CPU probes (WebGL2)";
}
