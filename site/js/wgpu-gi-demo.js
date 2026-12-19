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

/**
 * Synchronizes a demo's packed triangle BVH (`WGPT` full or `WGRF` refit) with
 * a WebGPU executor, respecting `?gi=probes` and optional `enabled` overrides.
 */
export async function syncDemoRtGi(exec, view, mode = "full", options = {}) {
  if (exec?.backend !== "webgpu" || typeof exec.uploadTraceScene !== "function") {
    return false;
  }
  const loc = options.location ?? globalThis.location;
  const { forceProbes } = readGiOptsFromLocation(loc?.search, loc?.hash);
  if (forceProbes || options.enabled === false) {
    exec.setRtGiEnabled?.(false);
    return false;
  }
  exec.setRtGiEnabled?.(true);
  const bytes =
    mode === "refit" && typeof view.refitTraceScene === "function"
      ? view.refitTraceScene()
      : view.packTraceScene();
  if (bytes && bytes.byteLength >= 80) {
    await exec.uploadTraceScene(bytes);
    return true;
  }
  return false;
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

/** Formats a concise human-readable GI backend readout string for demo HUDs. */
export function formatGiBackendLabel(exec) {
  if (exec?.backend === "webgpu" && exec.isRtGiFrameActive?.()) {
    const giMs = exec.lastGiGpuMs?.();
    return giMs != null ? `WebGPU ReSTIR GI (${giMs.toFixed(1)} ms)` : "WebGPU ReSTIR GI";
  }
  if (exec?.backend === "webgpu") return "WebGPU probes";
  return "CPU probes (WebGL2)";
}
