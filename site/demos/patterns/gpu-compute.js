// gpu-compute.js — Pure parameter/seeding helpers and GPU initialization for
// the reaction-diffusion (Animal Coat Patterns) demo.

import {
  GpuCanvasPresenter,
  GpuReactionDiffusionSim,
  GpuSimHost,
} from "../../js/gpu-sim.js";
import { PALETTES } from "./config.js";

/** Maps a named coat palette to normalized `[r, g, b, threshold]` GPU color endpoints. */
export function paletteEndpoints(paletteName, isGrayScott) {
  const stops = PALETTES[paletteName] || PALETTES.leopard;
  const lo = stops[0];
  const hi = stops[stops.length - 1];
  return {
    paletteLo: [lo[0] / 255, lo[1] / 255, lo[2] / 255, isGrayScott ? 0.04 : 0.65],
    paletteHi: [hi[0] / 255, hi[1] / 255, hi[2] / 255, isGrayScott ? 0.36 : 1.45],
  };
}

/** Builds GPU compute uniform options for Gray-Scott, Schnakenberg, or Gierer-Meinhardt. */
export function buildRdGpuParams(state, snap) {
  const r = snap.readouts;
  const { paletteLo, paletteHi } = paletteEndpoints(state.palette, state.isGrayScott);
  if (state.isGrayScott) {
    return {
      modelKind: 0,
      dt: 1.0,
      invDx2: 1.0,
      invDy2: 1.0,
      dilution: 0.0,
      dU: 0.16,
      dV: 0.08,
      param0: r.paramA || 0.028,
      param1: r.paramB || 0.062,
      paletteLo,
      paletteHi,
    };
  }
  if (state.preset === "gierer-meinhardt") {
    return {
      modelKind: 2,
      dt: 0.02,
      invDx2: 1.0,
      invDy2: 1.0,
      dilution: 0.0,
      dU: 0.015,
      dV: 0.015 * Math.max(1.0, r.diffusionRatio || 25.0),
      param0: 0.02,
      param1: 1.0,
      param2: 1.0,
      param3: 0.05,
      param4: 1.0,
      paletteLo,
      paletteHi,
    };
  }
  return {
    modelKind: 1,
    dt: 0.015,
    invDx2: 1.0,
    invDy2: 1.0,
    dilution: 0.0,
    dU: 0.05,
    dV: 0.05 * Math.max(1.0, r.diffusionRatio || 20.0),
    param0: 0.1,
    param1: 0.9,
    param2: 1.0,
    paletteLo,
    paletteHi,
  };
}

/** Generates a deterministic initial RGBA32F `(u, v, 0, 1)` field for GPU reaction-diffusion. */
export function seedRdGpuState(width, height, isGrayScott, seed) {
  const rgba = new Float32Array(width * height * 4);
  let s = (seed >>> 0) || 42;
  const rand = () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      if (isGrayScott) {
        const cx = x - width * 0.5;
        const cy = y - height * 0.5;
        const inSeed = (cx * cx + cy * cy) < (width * 0.06) * (width * 0.06);
        rgba[i] = inSeed ? 0.5 : 1.0;
        rgba[i + 1] = inSeed ? 0.25 + 0.04 * rand() : 0.0;
      } else {
        rgba[i] = 1.0 + (rand() - 0.5) * 0.08;
        rgba[i + 1] = 0.9 + (rand() - 0.5) * 0.08;
      }
      rgba[i + 3] = 1.0;
    }
  }
  return rgba;
}

/** Initializes the GPU reaction-diffusion driver and 2D WebGPU presenter, falling back cleanly on error. */
export async function initPatternsGpu({ gpuCtx, canvas }) {
  const gpuRes = gpuCtx.override?.resolution ?? 512;
  if (gpuCtx.backend !== "gpu" || !gpuCtx.device || !canvas) {
    return { gpuRes, gpuHost: null, gpuRd: null, gpuPresenter: null };
  }
  let gpuHost = null;
  let gpuRd = null;
  let gpuPresenter = null;
  try {
    canvas.width = gpuRes;
    canvas.height = gpuRes;
    gpuHost = new GpuSimHost(gpuCtx.device, { adapter: gpuCtx.adapter, adapterInfo: gpuCtx.adapterInfo });
    gpuRd = await GpuReactionDiffusionSim.create(gpuHost, { width: gpuRes, height: gpuRes });
    gpuPresenter = await GpuCanvasPresenter.create(gpuCtx.device, canvas);
    return { gpuRes, gpuHost, gpuRd, gpuPresenter };
  } catch (err) {
    gpuCtx.fallbackReason = err?.message || String(err);
    gpuRd?.destroy?.();
    gpuHost?.destroy?.();
    return { gpuRes, gpuHost: null, gpuRd: null, gpuPresenter: null };
  }
}
