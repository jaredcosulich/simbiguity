// gpu-compute.js — GPU anisotropic MTT wildfire spread bridge and snapshot
// environment packer for the 3D Wildfire demo.

import { GpuSimHost, GpuWildfireSim, exposeSimPath } from "../../js/gpu-sim.js";

/** Packs a CPU wildfire snapshot into RGBA32F GPU environment & state buffers. */
export function packWildfireGpuBuffers(snap, dstW, dstH) {
  const sw = Math.max(1, snap.width | 0);
  const sh = Math.max(1, snap.height | 0);
  const spreadEnv = new Float32Array(dstW * dstH * 4);
  const terrainEnv = new Float32Array(dstW * dstH * 4);
  const stateInit = new Float32Array(dstW * dstH * 4);
  let minElev = Infinity;
  let maxElev = -Infinity;
  const peakRate = Math.max(0.15, snap.readouts?.peakSpreadRateMs || 0.6);
  const lb = Math.max(1.0, snap.readouts?.aspectRatio || 1.5);
  const ecc = Math.sqrt(Math.max(0, 1 - 1 / (lb * lb)));
  for (let y = 0; y < dstH; y++) {
    const sy = Math.min(sh - 1, Math.floor((y / dstH) * sh));
    for (let x = 0; x < dstW; x++) {
      const sx = Math.min(sw - 1, Math.floor((x / dstW) * sw));
      const si = sy * sw + sx;
      const di = (y * dstW + x) * 4;
      const elev = snap.heights?.[si] ?? 0;
      if (elev < minElev) minElev = elev;
      if (elev > maxElev) maxElev = elev;
      const wx = snap.windX?.[si] ?? 1;
      const wz = snap.windZ?.[si] ?? 0;
      const wlen = Math.hypot(wx, wz);
      const fuel = snap.fuel?.[si] ?? 0;
      const arr = snap.arrival?.[si];
      const arrivalS = Number.isFinite(arr) ? arr : 1e20;
      const burn = snap.burn?.[si] ?? 0;
      spreadEnv[di] = fuel > 0 ? peakRate : 0;
      spreadEnv[di + 1] = ecc;
      spreadEnv[di + 2] = wlen > 1e-4 ? wx / wlen : 1;
      spreadEnv[di + 3] = wlen > 1e-4 ? wz / wlen : 0;

      terrainEnv[di] = elev;
      terrainEnv[di + 1] = 35.0;
      terrainEnv[di + 2] = snap.intensity?.[si] ?? 400;
      terrainEnv[di + 3] = fuel;

      stateInit[di] = arrivalS;
      stateInit[di + 1] = burn;
      stateInit[di + 2] = arrivalS < 1e19 ? arrivalS + 35.0 : 1e20;
      stateInit[di + 3] = burn === 1 ? (snap.intensity?.[si] ?? 400) : 0;
    }
  }
  return {
    spreadEnv,
    terrainEnv,
    stateInit,
    minElev: Number.isFinite(minElev) ? minElev : 0,
    maxElev: Number.isFinite(maxElev) ? maxElev : 50,
  };
}

/** Manages the GPU `GpuWildfireSim` lifecycle, texture hand-off, and DOM path badge. */
export function createWildfireGpuBridge({ doc, exec = null, gpuCtx = null, onAfterSync }) {
  let gpuHost = null;
  let gpuFire = null;
  let gpuMeta = { minElev: 0, maxElev: 50 };
  let gpuError = null;
  const gpuRes = gpuCtx?.override?.resolution ?? 256;

  const useGpu = () =>
    Boolean(gpuCtx?.backend === "gpu" && gpuCtx.device && exec?.backend === "webgpu" && !gpuError);

  const updateBadge = (snapshot, lastStepMs) => {
    const activeGpu = Boolean(useGpu() && gpuFire);
    const cpuDims = snapshot?.width ? `${snapshot.width}×${snapshot.height}` : "128×128";
    exposeSimPath(doc, {
      backend: activeGpu ? "gpu" : "cpu",
      resolution: activeGpu ? `${gpuRes}²` : cpuDims,
      software: Boolean(gpuCtx?.software),
      sharedDevice: Boolean(gpuCtx?.sharedDevice),
      fallbackReason: activeGpu ? null : (gpuError || gpuCtx?.fallbackReason || "WebGPU unavailable"),
      stepMs: lastStepMs,
    });
  };

  const syncFromSnapshot = (snapshot, lastStepMs) => {
    if (!snapshot || !snapshot.heights || !useGpu()) {
      gpuHost?.detachAllFrom?.(exec);
      updateBadge(snapshot, lastStepMs);
      return;
    }
    void (async () => {
      try {
        if (!gpuHost) {
          gpuHost = new GpuSimHost(gpuCtx.device, { adapter: gpuCtx.adapter, adapterInfo: gpuCtx.adapterInfo });
        }
        if (!gpuFire) {
          gpuFire = await GpuWildfireSim.create(gpuHost, { width: gpuRes, height: gpuRes });
        }
        const packed = packWildfireGpuBuffers(snapshot, gpuRes, gpuRes);
        gpuMeta = { minElev: packed.minElev, maxElev: packed.maxElev };
        gpuFire.uploadEnvironment(packed.spreadEnv, packed.terrainEnv, packed.stateInit);
        const cellM = (snapshot.width * (snapshot.cellSize || 6.0)) / gpuRes;
        gpuFire.step(8, {
          cellSizeM: cellM,
          elapsedS: snapshot.readouts?.timeS ?? 0,
          minElevM: gpuMeta.minElev,
          maxElevM: gpuMeta.maxElev,
          renderTextures: true,
        });
        gpuFire.bindToRenderer(exec, { terrainTexId: 0, glowTexId: 1 });
        updateBadge(snapshot, lastStepMs);
        onAfterSync?.();
      } catch (err) {
        gpuError = err?.message || String(err);
        gpuHost?.detachAllFrom?.(exec);
        updateBadge(snapshot, lastStepMs);
      }
    })();
  };

  const stepWithSnapshot = (snapshot) => {
    if (!useGpu() || !gpuFire || !snapshot?.width) return;
    const cellM = (snapshot.width * (snapshot.cellSize || 6.0)) / gpuRes;
    gpuFire.step(4, {
      cellSizeM: cellM,
      elapsedS: snapshot.readouts?.timeS ?? 0,
      minElevM: gpuMeta.minElev,
      maxElevM: gpuMeta.maxElev,
      renderTextures: true,
    });
    gpuFire.bindToRenderer(exec, { terrainTexId: 0, glowTexId: 1 });
  };

  return { updateBadge, syncFromSnapshot, stepWithSnapshot };
}
