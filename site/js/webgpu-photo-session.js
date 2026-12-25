// webgpu-photo-session.js — Hybrid WebGPU / CPU WASM PhotoRenderer session
// lifecycle with automatic fallback on unavailable/software adapters or
// unexpected device loss.

import {
  DEFAULT_PATHTRACE_WGSL_URL,
  cameraMetaFromArray,
  presentRgbaToCanvas,
  supportsHardwareWebGpu,
} from "./webgpu-photo-layout.js";
import { WebGpuPhotoExecutor } from "./webgpu-photo.js";

/** Builds the standard telemetry record for a CPU WASM fallback photo step. */
export function buildCpuTelemetry({
  fallbackReason,
  width,
  height,
  progress,
  wallMs,
  cpuStartMs,
  nowMs = performance.now(),
}) {
  return {
    backend: "cpu",
    fallbackReason,
    adapter: null,
    width,
    height,
    passesCompleted: progress,
    hasTimestampQuery: false,
    lastPassGpuMs: null,
    lastPassWallMs: wallMs,
    gpuTimeMsTotal: 0,
    wallTimeMsTotal: Math.max(0, nowMs - cpuStartMs),
    samplesPerSec: 0,
    lost: false,
  };
}

/**
 * Creates a Photo Mode session backed by `WebGpuPhotoExecutor` on hardware
 * WebGPU adapters, automatically falling back to the WASM CPU `PhotoRenderer`
 * whenever WebGPU is unavailable, only a software fallback adapter exists, or
 * WebGPU device initialization / execution fails.
 */
export async function createPhotoRendererSession({
  wasmView,
  width,
  height,
  seed = 0,
  shaderCode = null,
  shaderUrl = DEFAULT_PATHTRACE_WGSL_URL,
  fetchImpl = globalThis.fetch,
  gpu = globalThis.navigator?.gpu,
  allowFallback = false,
  cpuless = false,
  onFallback = null,
} = {}) {
  const w = Math.max(1, width | 0);
  const h = Math.max(1, height | 0);

  let backend = cpuless ? "unavailable" : "cpu";
  let fallbackReason = null;
  let executor = null;
  let cpuStartMs = 0;
  let destroyed = false;

  const initCpuFallback = (reason) => {
    if (destroyed) return;
    fallbackReason = reason;
    if (executor) {
      const old = executor;
      executor = null;
      old.destroy();
    }
    if (cpuless) {
      backend = "unavailable";
      onFallback?.(reason);
      return;
    }
    backend = "cpu";
    cpuStartMs = performance.now();
    wasmView.photoBegin(w, h);
    onFallback?.(reason);
  };

  const probe = await supportsHardwareWebGpu({ gpu, allowFallback });
  if (probe.supported) {
    try {
      executor = await WebGpuPhotoExecutor.create({
        shaderCode,
        shaderUrl,
        fetchImpl,
        gpu,
        allowFallback,
        onDeviceLost: (info) => {
          if (destroyed || info?.reason === "destroyed") return;
          initCpuFallback(`WebGPU device lost (${info?.message || info?.reason || "unknown"})`);
        },
      });
      const sceneBytes = await wasmView.packTraceScene();
      const camFloats = await wasmView.traceCamera(w, h);
      const meta = cameraMetaFromArray(camFloats);
      executor.uploadScene(sceneBytes);
      executor.beginFrame({ width: w, height: h, meta, seed });
      backend = "webgpu";
    } catch (err) {
      initCpuFallback(`WebGPU init failed: ${err?.message || String(err)}`);
    }
  } else {
    initCpuFallback(probe.reason || "Hardware WebGPU unavailable");
  }

  return {
    get backend() {
      return backend;
    },
    get fallbackReason() {
      return fallbackReason;
    },
    get adapterInfo() {
      return executor?.adapterInfo ?? probe.adapterInfo ?? null;
    },
    async step({ passes = 1, cpuBudgetMs = 24 } = {}) {
      if (backend === "webgpu" && executor) {
        try {
          return await executor.stepPass(passes);
        } catch (err) {
          initCpuFallback(`WebGPU pass failed: ${err?.message || String(err)}`);
        }
      }
      if (cpuless || backend === "unavailable") {
        return {
          backend: "unavailable",
          fallbackReason,
          adapter: null,
          width: w,
          height: h,
          passesCompleted: 0,
          hasTimestampQuery: false,
          lastPassGpuMs: null,
          lastPassWallMs: 0,
          gpuTimeMsTotal: 0,
          wallTimeMsTotal: 0,
          samplesPerSec: 0,
          lost: true,
        };
      }
      const t0 = performance.now();
      await wasmView.photoStep(cpuBudgetMs);
      const now = performance.now();
      return buildCpuTelemetry({
        fallbackReason,
        width: w,
        height: h,
        progress: await wasmView.photoProgress(),
        wallMs: now - t0,
        cpuStartMs,
        nowMs: now,
      });
    },
    async readFloatImage() {
      if (backend === "webgpu" && executor) {
        return executor.readFloatImage();
      }
      return null;
    },
    async readPixels() {
      if (backend === "webgpu" && executor) {
        return executor.readPixels();
      }
      if (cpuless || backend === "unavailable") return null;
      return wasmView.photoPixels();
    },
    async presentToCanvas(canvasOrCtx) {
      if (backend === "webgpu" && executor) {
        return executor.presentToCanvas(canvasOrCtx);
      }
      if (cpuless || backend === "unavailable") return null;
      return presentRgbaToCanvas(canvasOrCtx, await wasmView.photoPixels(), w, h);
    },
    destroy() {
      destroyed = true;
      if (executor) {
        const old = executor;
        executor = null;
        old.destroy();
      }
    },
  };
}
