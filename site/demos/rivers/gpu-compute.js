// gpu-compute.js — GPU shallow-water compute bridge and snapshot upsampler
// for the 3D Rivers & Floods demo.

import { GpuShallowWaterSim, GpuSimHost, exposeSimPath, parseSimOverride } from "../../js/gpu-sim.js";

/** Bilinearly upsamples a CPU shallow-water snapshot onto a GPU `dstW × dstH` RGBA32F state array. */
export function upsampleRiverSnapshotToRgba32f(snap, dstW, dstH) {
  const out = new Float32Array(dstW * dstH * 4);
  const sw = Math.max(1, snap.width | 0);
  const sh = Math.max(1, snap.height | 0);
  let minBed = Infinity;
  let maxBed = -Infinity;
  const sample = (arr, u, v) => {
    const gx = Math.max(0, Math.min(sw - 1, u * (sw - 1)));
    const gz = Math.max(0, Math.min(sh - 1, v * (sh - 1)));
    const x0 = Math.floor(gx);
    const z0 = Math.floor(gz);
    const x1 = Math.min(sw - 1, x0 + 1);
    const z1 = Math.min(sh - 1, z0 + 1);
    const tx = gx - x0;
    const tz = gz - z0;
    const c00 = arr[z0 * sw + x0] ?? 0;
    const c10 = arr[z0 * sw + x1] ?? 0;
    const c01 = arr[z1 * sw + x0] ?? 0;
    const c11 = arr[z1 * sw + x1] ?? 0;
    return (c00 + (c10 - c00) * tx) * (1 - tz) + (c01 + (c11 - c01) * tx) * tz;
  };
  for (let y = 0; y < dstH; y++) {
    const v = dstH > 1 ? y / (dstH - 1) : 0;
    for (let x = 0; x < dstW; x++) {
      const u = dstW > 1 ? x / (dstW - 1) : 0;
      const h = Math.max(0, sample(snap.depth, u, v));
      const vx = snap.vx ? sample(snap.vx, u, v) : 0;
      const vz = snap.vz ? sample(snap.vz, u, v) : 0;
      const bed = sample(snap.bed, u, v);
      if (bed < minBed) minBed = bed;
      if (bed > maxBed) maxBed = bed;
      const i = (y * dstW + x) * 4;
      out[i] = h;
      out[i + 1] = h * vx;
      out[i + 2] = h * vz;
      out[i + 3] = bed;
    }
  }
  return { rgba32f: out, minBed: Number.isFinite(minBed) ? minBed : 0, maxBed: Number.isFinite(maxBed) ? maxBed : 10 };
}

/** Manages the GPU shallow-water compute lifecycle, grid selector, and DOM badge. */
export function createRiversGpuBridge({ doc, win, exec, gpuCtx = null, onAfterSync, onCpuSelected }) {
  const simOverride = parseSimOverride(win.location?.search ?? "", win.location?.hash ?? "");
  let simForceCpu = simOverride.mode === "cpu";
  let gpuRes = simOverride.resolution ?? 512;
  let gpuHost = null;
  let gpuSw = null;
  let gpuSwRes = 0;
  let gpuBedBounds = { minBed: 0, maxBed: 10 };
  let gpuError = null;
  let gpuInitEpoch = 0;

  const useGpuCompute = () =>
    Boolean(gpuCtx?.backend === "gpu" && gpuCtx.device && exec?.backend === "webgpu" && !simForceCpu && !gpuError);

  const updateBadge = (snapshot, lastStepMs) => {
    const activeGpu = Boolean(useGpuCompute() && gpuSw);
    const cpuDims = snapshot ? `${snapshot.width}×${snapshot.height}` : "64×48";
    exposeSimPath(doc, {
      backend: activeGpu ? "gpu" : "cpu",
      resolution: activeGpu ? `${gpuSwRes}²` : cpuDims,
      software: Boolean(gpuCtx?.software),
      sharedDevice: Boolean(gpuCtx?.sharedDevice),
      fallbackReason: activeGpu
        ? null
        : (simForceCpu ? "CPU reference selected" : (gpuError || gpuCtx?.fallbackReason || "WebGPU unavailable")),
      stepMs: lastStepMs,
    });
    const gridEl = doc.getElementById?.("r-grid");
    if (gridEl) {
      gridEl.textContent = activeGpu
        ? `${gpuSwRes} × ${gpuSwRes} GPU (${(gpuSwRes * gpuSwRes).toLocaleString()} cells)`
        : `${cpuDims} CPU ref`;
    }
  };

  const syncFromSnapshot = (snapshot, state, lastStepMs) => {
    if (!snapshot || !useGpuCompute()) {
      gpuHost?.detachAllFrom?.(exec);
      updateBadge(snapshot, lastStepMs);
      return;
    }
    const epoch = ++gpuInitEpoch;
    const targetRes = gpuRes;
    const stateCopy = { ...state };
    void (async () => {
      try {
        if (!gpuHost) {
          gpuHost = new GpuSimHost(gpuCtx.device, { adapter: gpuCtx.adapter, adapterInfo: gpuCtx.adapterInfo });
        }
        if (!gpuSw || gpuSwRes !== targetRes) {
          gpuSw?.destroy?.();
          gpuSw = await GpuShallowWaterSim.create(gpuHost, { width: targetRes, height: targetRes });
          gpuSwRes = targetRes;
        }
        if (epoch !== gpuInitEpoch) return;
        const { rgba32f, minBed, maxBed } = upsampleRiverSnapshotToRgba32f(snapshot, targetRes, targetRes);
        gpuBedBounds = { minBed, maxBed };
        gpuSw.uploadState(rgba32f);
        const dxGpu = (snapshot.width * snapshot.cellSize) / targetRes;
        gpuSw.step(2, {
          dt: Math.min(0.012, (0.25 * dxGpu) / 6.0),
          dx: dxGpu,
          manningN: stateCopy.manningN,
          rainMs: stateCopy.rain / 3_600_000,
          boundaryMode: stateCopy.scene === "basin" ? 0 : 1,
          overlayMode: stateCopy.overlay === "froude" ? 1 : 0,
          minBed,
          maxBed,
          renderTexture: true,
        });
        gpuSw.bindToRenderer(exec, 2);
        updateBadge(snapshot, lastStepMs);
        onAfterSync?.();
      } catch (err) {
        gpuError = err?.message || String(err);
        gpuHost?.detachAllFrom?.(exec);
        updateBadge(snapshot, lastStepMs);
      }
    })();
  };

  const stepWithSnapshot = (snapshot, state, stepDt) => {
    if (!useGpuCompute() || !gpuSw) return;
    const dxGpu = (snapshot.width * snapshot.cellSize) / gpuSwRes;
    const subDt = Math.min(0.012, (0.25 * dxGpu) / 6.0);
    const subSteps = Math.max(1, Math.min(8, Math.round((2 * stepDt) / subDt)));
    gpuSw.step(subSteps, {
      dt: subDt,
      dx: dxGpu,
      manningN: state.manningN,
      rainMs: state.rain / 3_600_000,
      boundaryMode: state.scene === "basin" ? 0 : 1,
      overlayMode: state.overlay === "froude" ? 1 : 0,
      minBed: gpuBedBounds.minBed,
      maxBed: gpuBedBounds.maxBed,
      renderTexture: true,
    });
    gpuSw.bindToRenderer(exec, 2);
  };

  const gpuGridSelect = doc.getElementById?.("gpu-grid");
  if (gpuGridSelect?.addEventListener) {
    if (simForceCpu) gpuGridSelect.value = "cpu";
    else if (gpuRes === 256 || gpuRes === 512 || gpuRes === 1024) gpuGridSelect.value = `gpu-${gpuRes}`;
    gpuGridSelect.addEventListener("change", () => {
      const val = gpuGridSelect.value;
      if (val === "cpu") {
        simForceCpu = true;
        gpuHost?.detachAllFrom?.(exec);
        onCpuSelected?.();
      } else {
        simForceCpu = false;
        gpuRes = Number.parseInt(val.replace("gpu-", ""), 10) || 512;
        onAfterSync?.(true);
      }
    });
  }

  return {
    updateBadge,
    syncFromSnapshot,
    stepWithSnapshot,
    dispose() {
      gpuSw?.destroy?.();
      gpuHost?.destroy?.();
    },
  };
}
