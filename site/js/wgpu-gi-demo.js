// wgpu-gi-demo.js — Shared demo helpers for reading WebGPU GI URL flags,
// uploading/refitting WGPT/WGRF trace scenes, settling initial GI frames,
// and formatting live GI backend readouts across interior demos.

import { isSoftwareExecutor } from "./renderer-select.js";

/** Default linear GI resolution scale (0.5 = half-res GI upsampled bilaterally). */
export const DEFAULT_DEMO_GI_SCALE = 0.5;

/** Parses `gi=probes`, `giFrames=<1..256>`, and `giScale=<0.25..1>` from query string and URL hash. */
export function readGiOptsFromLocation(search = "", hash = "") {
  const merged = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams(String(hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const rawFrames = Number(merged.get("giFrames"));
  const rawScaleStr = merged.get("giScale");
  const rawScale = rawScaleStr !== null && rawScaleStr !== "" ? Number(rawScaleStr) : NaN;
  return {
    forceProbes: merged.get("gi") === "probes",
    giFrames: Number.isFinite(rawFrames) && rawFrames > 0 ? Math.min(256, Math.round(rawFrames)) : null,
    giScale:
      Number.isFinite(rawScale) && rawScale > 0
        ? Math.max(0.25, Math.min(1.0, rawScale))
        : null,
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
 * a WebGPU executor, respecting `?gi=probes`, `#giScale=<0.25..1>`, and
 * optional `enabled` overrides while recording CPU + upload refit timings.
 * Prefers pre-packed worker bytes (`options.traceBytes`) or zero-copy WASM
 * linear-memory views (`packTraceSceneView` / `refitTraceSceneView`) when the
 * executor can upload synchronously without an intermediate JS copy.
 */
export async function syncDemoRtGi(exec, view, mode = "full", options = {}) {
  if (exec?.backend !== "webgpu" || typeof exec.uploadTraceScene !== "function") {
    return false;
  }
  const loc = options.location ?? globalThis.location;
  const { forceProbes, giScale } = readGiOptsFromLocation(loc?.search, loc?.hash);
  if (forceProbes || options.enabled === false) {
    exec.setRtGiEnabled?.(false);
    if (forceProbes && typeof view?.bakeProbes === "function") {
      await view.bakeProbes();
    }
    return false;
  }
  const effectiveScale = options.giScale ?? giScale ?? DEFAULT_DEMO_GI_SCALE;
  exec.setRtGiScale?.(effectiveScale);
  exec.setRtGiEnabled?.(true);
  const uploadOpts = { giScale: effectiveScale };
  if (options.traceBytes && options.traceBytes.byteLength >= 80) {
    await exec.uploadTraceScene(options.traceBytes, uploadOpts);
    return true;
  }
  const useRefit = mode === "refit";
  const recordRefitTiming = (t0) => {
    if (useRefit && typeof performance !== "undefined") {
      const refitMs = performance.now() - t0;
      exec.giEngine?.recordRefitMs?.(refitMs);
      globalThis.__browserBenchProbe?.recordGiSample?.(
        exec.lastGiGpuMs?.(),
        exec.lastGiStageMs?.(),
        refitMs,
      );
    }
  };
  const hasZeroCopyView = useRefit
    ? typeof view.refitTraceSceneView === "function"
    : typeof view.packTraceSceneView === "function";
  if (hasZeroCopyView && typeof exec.ensureGiEngine === "function") {
    await exec.ensureGiEngine(uploadOpts);
    const t0 = useRefit && typeof performance !== "undefined" ? performance.now() : 0;
    const viewBytes = useRefit ? view.refitTraceSceneView() : view.packTraceSceneView();
    if (viewBytes && viewBytes.byteLength >= 80) {
      await exec.uploadTraceScene(viewBytes, uploadOpts);
      recordRefitTiming(t0);
      return true;
    }
    return false;
  }
  const isRefit = useRefit && typeof view.refitTraceScene === "function";
  const t0 = isRefit && typeof performance !== "undefined" ? performance.now() : 0;
  const bytes = isRefit ? await view.refitTraceScene() : await view.packTraceScene();
  if (bytes && bytes.byteLength >= 80) {
    await exec.uploadTraceScene(bytes, uploadOpts);
    if (isRefit) recordRefitTiming(t0);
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

/** Formats per-stage WebGPU ReSTIR GI millisecond breakdown for HUD tooltips. */
export function formatGiStageTooltip(stages) {
  if (!stages || typeof stages !== "object") return "";
  const parts = [
    `trace ${(stages.restirMs ?? 0).toFixed(1)} ms`,
    `denoise ${(stages.denoiseMs ?? 0).toFixed(1)} ms`,
  ];
  if (stages.upsampleMs > 0) parts.push(`upsample ${stages.upsampleMs.toFixed(1)} ms`);
  if (stages.probesMs > 0) parts.push(`probes ${stages.probesMs.toFixed(1)} ms`);
  if (stages.refitMs != null) parts.push(`refit ${stages.refitMs.toFixed(1)} ms`);
  return parts.join(" · ");
}

const PASS_SHORT_LABELS = Object.freeze({
  "gi-probe-trace": "probes",
  "gi-restir-initial": "init",
  "gi-restir-temporal": "temp",
  "gi-restir-spatial": "spat",
  "dn-temporal": "dnT",
  "dn-upsample": "up",
});

/** Formats a compact per-pass GI millisecond readout for the visible HUD row. */
export function formatGiPerPassSummary(stages) {
  if (!stages || typeof stages !== "object") return "–";
  const perPass = stages.perPassMs;
  if (perPass && typeof perPass === "object") {
    const parts = [];
    let atrousSum = 0;
    let atrousCount = 0;
    for (const [label, ms] of Object.entries(perPass)) {
      if (typeof ms !== "number" || !Number.isFinite(ms)) continue;
      if (label.startsWith("dn-atrous-")) {
        atrousSum += ms;
        atrousCount += 1;
        continue;
      }
      const short = PASS_SHORT_LABELS[label] ?? label;
      parts.push(`${short} ${ms.toFixed(1)}`);
    }
    if (atrousCount > 0) {
      const upIdx = parts.findIndex((p) => p.startsWith("up "));
      const item = `atr×${atrousCount} ${atrousSum.toFixed(1)}`;
      if (upIdx >= 0) parts.splice(upIdx, 0, item);
      else parts.push(item);
    }
    if (parts.length > 0) return `${parts.join(" · ")} ms`;
  }
  const fallback = formatGiStageTooltip(stages);
  return fallback || "–";
}

/** Applies `#giScale=<0.25..1>` from `loc` to a WebGPU executor, returning `true` when scale changed. */
export function syncGiScaleFromLocation(exec, loc = globalThis.location) {
  if (exec?.backend !== "webgpu") return false;
  const { giScale } = readGiOptsFromLocation(loc?.search, loc?.hash);
  const nextScale = giScale ?? DEFAULT_DEMO_GI_SCALE;
  const changed = exec.rtGiScale !== nextScale;
  exec.setRtGiScale?.(nextScale);
  return changed;
}
