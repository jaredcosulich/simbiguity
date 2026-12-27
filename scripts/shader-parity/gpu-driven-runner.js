// gpu-driven-runner.js — headless Chromium Dawn verification driver for
// GPU-driven static geometry: FLIP parity (`gpuDriven=1` vs `gpuDriven=0`),
// 60-frame flagship walk GPU frustum-cull agreement against CPU
// `planes_intersect_aabb`, GPU cull compute timestamps, advisory Hi-Z
// occludable fraction, and steady main-thread executor time ratio.

import path from "node:path";

import { median } from "../browser-bench/stats.js";
import { runInWebGPUBrowser } from "../webgpu-prototype/webgpu-harness.js";

/** Formats a WebGPU adapter description and classifies whether it is software-backed. */
export function classifyWebGpuAdapter(adapterInfo) {
  const info = adapterInfo && typeof adapterInfo === "object" ? adapterInfo : {};
  const adapterDesc = [info.vendor, info.architecture, info.device, info.description]
    .filter(Boolean)
    .join(" ");
  const isSoftware =
    Boolean(info.isFallbackAdapter) ||
    /swiftshader|llvmpipe|software|microsoft basic/i.test(adapterDesc);
  return { adapterDesc, isSoftware };
}

/**
 * Summarizes alternating paired legacy (off) vs GPU-driven (on) executor burst
 * durations (ms/exec) into per-pair ratios, min/median/max spread, and medians.
 */
export function summarizePairedExecutorTimings(offSamples, onSamples) {
  if (!Array.isArray(offSamples) || !Array.isArray(onSamples)) {
    throw new Error("offSamples and onSamples must be arrays");
  }
  if (offSamples.length === 0 || offSamples.length !== onSamples.length) {
    throw new Error(
      `paired executor timings require equal non-empty arrays (got off=${offSamples.length}, on=${onSamples.length})`,
    );
  }
  const pairRatios = [];
  for (let i = 0; i < offSamples.length; i++) {
    const offMs = offSamples[i];
    const onMs = onSamples[i];
    if (!Number.isFinite(offMs) || offMs < 0 || !Number.isFinite(onMs) || onMs < 0) {
      throw new Error(`invalid timing pair at index ${i}: off=${offMs}, on=${onMs}`);
    }
    pairRatios.push(offMs > 0 ? onMs / offMs : Infinity);
  }
  const sorted = [...pairRatios].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const medianRatio =
    sorted.length % 2 === 1 ? sorted[mid] : 0.5 * (sorted[mid - 1] + sorted[mid]);
  return {
    pairRatios,
    offSteadyMs: median(offSamples),
    onSteadyMs: median(onSamples),
    medianRatio,
    minRatio: sorted[0],
    maxRatio: sorted[sorted.length - 1],
  };
}

// Serialized into the headless Chromium page by runInWebGPUBrowser (must stay self-contained).
async function runFlagshipGpuDrivenInPage({ width: w, height: h, walkFrames: frames, benchIters, trials }) {
  if (!navigator.gpu) return { ok: false, reason: "navigator.gpu unavailable" };
  const adapter =
    (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
    (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
  if (!adapter) return { ok: false, reason: "no WebGPU adapter" };
  const hasTs = adapter.features?.has?.("timestamp-query") ?? false;
  const device = await adapter.requestDevice(
    hasTs ? { requiredFeatures: ["timestamp-query"] } : {},
  );
  const adapterInfo = {
    vendor: adapter.info?.vendor ?? "",
    architecture: adapter.info?.architecture ?? "",
    device: adapter.info?.device ?? "",
    description: adapter.info?.description ?? "",
    isFallbackAdapter: Boolean(adapter.info?.isFallbackAdapter),
  };
  const descText = [adapterInfo.vendor, adapterInfo.architecture, adapterInfo.device, adapterInfo.description]
    .filter(Boolean)
    .join(" ");
  const isSoftwareAdapter =
    adapterInfo.isFallbackAdapter || /swiftshader|llvmpipe|software|microsoft basic/i.test(descText);
  // Software adapters (SwiftShader) take ~0.5s/frame to drain on CPU, so 16
  // iterations/burst keeps off bursts >18ms and on bursts ~8-10ms without
  // tripping page-evaluate timeouts or IPC backpressure; hardware GPUs use 48.
  const effectiveBenchIters = benchIters ?? (isSoftwareAdapter ? 16 : 48);

  const validationErrors = [];
  device.addEventListener("uncapturederror", (ev) => {
    validationErrors.push(ev.error?.message || String(ev.error));
  });

  const { loadRender } = await import("/js/engines/render.js");
  const { WebGPUExecutor } = await import("/js/webgpu-executor.js");

  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  document.body.appendChild(canvas);

  const exec = await WebGPUExecutor.create(canvas, adapter, device, {
    shaderBaseUrl: `${location.origin}/js/webgpu-executor.js`,
    prewarm: false,
    verifyShaders: true,
  });
  exec.enableReadback(true);
  exec.setRtGiEnabled(false);

  const { Flagship } = await loadRender("/pkg/simbiguity_render_wasm.wasm");
  const viewOff = new Flagship(0, 0, 1);
  const viewOn = new Flagship(0, 0, 1);
  viewOn.setGpuDriven(true);

  for (const m of viewOff.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs, m.skin ?? null, m.wear ?? null);
  }
  for (const t of viewOff.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }

  // 1. Default view FLIP parity: gpuDriven=false vs gpuDriven=true.
  exec.execute(viewOff.frame(w, h));
  const offWords2 = viewOff.frame(w, h);
  exec.execute(offWords2);
  await device.queue.onSubmittedWorkDone();
  const rgbaOff = await exec.readCanvasRgba();

  exec.execute(viewOn.frame(w, h));
  const onWords2 = viewOn.frame(w, h);
  exec.execute(onWords2);
  await device.queue.onSubmittedWorkDone();
  const rgbaOn = await exec.readCanvasRgba();

  // Steady main-thread executor ms: alternating paired off/on bursts with
  // queue drains before and after each burst so IPC backpressure cannot leak.
  const measureBurst = async (words) => {
    exec.execute(words);
    await device.queue.onSubmittedWorkDone();
    const t0 = performance.now();
    for (let k = 0; k < effectiveBenchIters; k++) exec.execute(words);
    const ms = (performance.now() - t0) / effectiveBenchIters;
    await device.queue.onSubmittedWorkDone();
    return ms;
  };
  const offSamples = [];
  const onSamples = [];
  for (let trial = 0; trial < trials; trial++) {
    let offMs;
    let onMs;
    if ((trial & 1) === 0) {
      offMs = await measureBurst(offWords2);
      onMs = await measureBurst(onWords2);
    } else {
      onMs = await measureBurst(onWords2);
      offMs = await measureBurst(offWords2);
    }
    offSamples.push(offMs);
    onSamples.push(onMs);
  }

  // 2. Scripted 60-frame walk: compare GPU cull indirect args vs CPU planes_intersect_aabb.
  let totalCpuVisibleDropped = 0;
  let maxDraws = 0;
  let minGpuKept = Infinity;
  let hizSample = null;
  let cullGpuMsSample = null;
  for (let f = 0; f < frames; f++) {
    const angle = (f / frames) * Math.PI * 2;
    viewOn.step(0.5 * Math.cos(angle), 0.3 * Math.sin(angle), 1 / 60);
    viewOn.look(0.06, 0.0);
    exec.execute(viewOn.frame(w, h));
    await device.queue.onSubmittedWorkDone();
    const audit = await exec.evaluateSegmentCullAndHiz(0, {
      depthTargetId: 0,
      includeHiz: f === Math.floor(frames / 2),
    });
    if (audit) {
      totalCpuVisibleDropped += audit.cpuVisibleDropped;
      if (audit.totalDraws > maxDraws) maxDraws = audit.totalDraws;
      if (audit.gpuKept < minGpuKept) minGpuKept = audit.gpuKept;
      if (audit.hizOccludableFraction !== null) hizSample = audit.hizOccludableFraction;
      if (audit.cullGpuMs !== null) cullGpuMsSample = audit.cullGpuMs;
    }
  }

  const stats = exec.getSegmentStats();
  exec.destroy();
  canvas.remove();

  return {
    ok: true,
    adapterInfo,
    validationErrors,
    width: w,
    height: h,
    rgbaOff: Array.from(rgbaOff.rgba),
    rgbaOn: Array.from(rgbaOn.rgba),
    offSamples,
    onSamples,
    benchIters: effectiveBenchIters,
    totalCpuVisibleDropped,
    maxDraws,
    minGpuKept: Number.isFinite(minGpuKept) ? minGpuKept : 0,
    hizOccludableFraction: hizSample,
    cullGpuMs: cullGpuMsSample,
    stats,
  };
}

/**
 * Runs the flagship period room on real headless Chromium Dawn WebGPU with
 * `gpuDriven=false` and `gpuDriven=true` (plus a 60-frame walk readback),
 * returning RGBA frames, cull-drop counts, Hi-Z occlusion potential, cull
 * compute timestamps, and paired steady main-thread executor durations.
 */
export async function verifyFlagshipGpuDrivenInBrowser({
  repoRoot,
  width = 160,
  height = 100,
  walkFrames = 60,
  benchIters = null,
  trials = 9,
  timeoutMs = 480_000,
} = {}) {
  const res = await runInWebGPUBrowser(
    runFlagshipGpuDrivenInPage,
    { width, height, walkFrames, benchIters, trials },
    {
      repoRoot,
      staticDirs: { "/": path.join(repoRoot, "site") },
      cors: true,
      timeoutMs,
    },
  );
  if (!res.available) return { available: false, reason: res.reason };
  if (!res.value?.ok) return { available: false, reason: res.value?.reason ?? "WebGPU unavailable" };
  const { adapterDesc, isSoftware } = classifyWebGpuAdapter(res.value.adapterInfo);
  const timing = summarizePairedExecutorTimings(res.value.offSamples, res.value.onSamples);
  return {
    available: true,
    ...res.value,
    adapterDesc,
    isSoftware,
    ...timing,
  };
}
