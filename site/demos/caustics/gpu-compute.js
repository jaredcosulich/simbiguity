// gpu-compute.js — GPU caustics compute bridge and spherical water-lens
// heightfield builder for the 3D Caustics demo.

import { GpuCausticsSim, GpuSimHost, exposeSimPath } from "../../js/gpu-sim.js";
import { presetRippleSources } from "./controls.js";
import { lensApertureForRadius } from "./state.js";

/** Builds a centered spherical-cap water-lens heightfield (`Float32Array`, length `res*res`). */
export function buildGpuLensHeights(gpuRes, lensRadius, poolSpan) {
  const heights = new Float32Array(gpuRes * gpuRes);
  const ap = lensApertureForRadius(lensRadius, poolSpan);
  const cell = poolSpan / Math.max(1, gpuRes - 1);
  const cx = 0.5 * (gpuRes - 1) * cell;
  const base = Math.sqrt(Math.max(0, lensRadius * lensRadius - ap * ap));
  for (let j = 0; j < gpuRes; j++) {
    const dz = j * cell - cx;
    for (let i = 0; i < gpuRes; i++) {
      const dx = i * cell - cx;
      const d2 = dx * dx + dz * dz;
      if (d2 < ap * ap) {
        heights[j * gpuRes + i] = Math.sqrt(Math.max(0, lensRadius * lensRadius - d2)) - base;
      }
    }
  }
  return heights;
}

/** Manages the GPU `GpuCausticsSim` lifecycle, texture hand-off, and DOM path badge. */
export function createCausticsGpuBridge({ doc, poolSpan, nx, ny, nWater, perf = performance }) {
  let exec = null;
  let gpuCtx = null;
  let gpuHost = null;
  let gpuCaustics = null;
  let gpuRes = 512;
  let gpuSimTime = 0;
  let lastSimStepMs = null;

  const isActive = () => Boolean(gpuCaustics && exec?.backend === "webgpu");

  return {
    isActive,
    get resolution() { return gpuRes; },
    setLastCpuStepMs(ms) { lastSimStepMs = ms; },

    async init(selectedExec, ctx) {
      exec = selectedExec;
      gpuCtx = ctx;
      gpuRes = ctx?.override?.resolution ?? 512;
      if (ctx?.backend !== "gpu" || !ctx.device || exec?.backend !== "webgpu") return false;
      try {
        gpuHost = new GpuSimHost(ctx.device, { adapter: ctx.adapter, adapterInfo: ctx.adapterInfo });
        gpuCaustics = await GpuCausticsSim.create(gpuHost, { width: gpuRes, height: gpuRes });
        return true;
      } catch (err) {
        ctx.fallbackReason = err?.message || String(err);
        gpuCaustics?.destroy?.();
        gpuHost?.destroy?.();
        gpuCaustics = null;
        return false;
      }
    },

    resetField(preset, lensRadius) {
      if (!gpuCaustics) return;
      gpuSimTime = 0;
      const heights = preset === "lens"
        ? buildGpuLensHeights(gpuRes, lensRadius, poolSpan)
        : new Float32Array(gpuRes * gpuRes);
      gpuCaustics.uploadHeights(heights);
    },

    sync(state, waveSteps = 0, drop = null) {
      if (!isActive()) return;
      const t0 = perf.now();
      gpuSimTime += waveSteps * (1 / 60);
      const scale = gpuRes / poolSpan;
      const sources = state.preset === "ripples"
        ? presetRippleSources(poolSpan).map(([x, y, freq, amp]) => [x * scale, y * scale, freq * 6.2831853, amp])
        : [];
      gpuCaustics.stepAndEval(waveSteps, {
        basin: state.basin,
        cellSize: poolSpan / Math.max(1, gpuRes - 1),
        depth: state.depth,
        sunAltDeg: state.sunAltDeg,
        sunAzDeg: state.sunAzDeg,
        dispersion: state.dispersion,
        nWater,
        time: gpuSimTime,
        sources,
        drop,
      });
      lastSimStepMs = perf.now() - t0;
      gpuCaustics.bindToRenderer(exec, { floorTexId: 0, surfaceTexId: 1 });
    },

    updateBadge() {
      const activeGpu = isActive();
      exposeSimPath(doc, {
        backend: activeGpu ? "gpu" : "cpu",
        resolution: activeGpu ? `${gpuRes}²` : `${nx}×${ny}`,
        software: Boolean(gpuCtx?.software),
        sharedDevice: Boolean(gpuCtx?.sharedDevice),
        fallbackReason: activeGpu ? null : (gpuCtx?.fallbackReason || "WebGPU unavailable"),
        stepMs: lastSimStepMs,
      });
    },
  };
}
