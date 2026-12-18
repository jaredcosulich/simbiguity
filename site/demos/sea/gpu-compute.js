// gpu-compute.js — GPU spectral ocean compute bridge, command-buffer scale
// extraction, simulation-path badge updates, and CPU comparison pane rendering
// for the open sea and lakes demo.

import { decodeCommands, UNIFORMS } from "../../js/command-decode.js";
import { DEFAULT_CASCADE_SIZES_4 } from "../../js/gpu-ocean-sim.js";
import { GpuOceanSim, GpuSimHost, exposeSimPath } from "../../js/gpu-sim.js";

const OCEAN_SCALE_SLOT = UNIFORMS.indexOf("u_oceanScale");

/** Extracts `(maxDispXz, maxHeight, foamStrength)` from an encoded ocean command buffer. */
export function extractOceanScale(words) {
  try {
    const cmds = decodeCommands(words);
    for (const c of cmds) {
      if (c.op === "vec4" && c.slot === OCEAN_SCALE_SLOT) {
        return {
          maxDispXz: Math.max(0.5, c.value[0] || 4.5),
          maxHeight: Math.max(0.5, c.value[1] || 4.5),
          foamStrength: Math.max(0.5, c.value[3] || 1.2),
        };
      }
    }
  } catch {
    // Fallback when mock/short test command buffers are passed in unit tests.
  }
  return { maxDispXz: 4.5, maxHeight: 4.5, foamStrength: 1.2 };
}

/** Updates the simulation-path badge and GPU-vs-CPU comparison DOM metadata. */
export function updateSeaSimBadge(doc, {
  activeGpu,
  gpuActiveRes,
  requestedRes,
  simMode,
  compare,
  gpuCtx,
  fallbackReason,
  gpuStepMs,
  cpuStepMs,
}) {
  const resLabel = activeGpu ? `${gpuActiveRes}² × 4` : "128² × 4 (half-float)";
  const effectiveReason = activeGpu
    ? null
    : (simMode === "cpu" ? "CPU fallback selected" : (fallbackReason || gpuCtx?.fallbackReason || "WebGPU unavailable"));
  exposeSimPath(doc, {
    backend: activeGpu ? "gpu" : "cpu",
    resolution: resLabel,
    software: Boolean(gpuCtx?.software),
    sharedDevice: Boolean(gpuCtx?.sharedDevice),
    fallbackReason: effectiveReason,
    stepMs: activeGpu ? gpuStepMs : cpuStepMs,
  });

  const viewGrid = doc.getElementById?.("view-grid");
  const primaryBadge = doc.getElementById?.("primary-pane-badge");
  const cpuPane = doc.getElementById?.("cpu-compare-pane");
  const cmpSummary = doc.getElementById?.("compare-summary");
  const comparing = Boolean(compare);
  if (viewGrid?.classList) viewGrid.classList.toggle("comparing", comparing);
  if (primaryBadge) primaryBadge.hidden = !comparing;
  if (cpuPane) cpuPane.hidden = !comparing;
  if (cmpSummary) cmpSummary.hidden = !comparing;
  if (!comparing) return;

  const gpuTitle = doc.getElementById?.("compare-gpu-title");
  const gpuMeta = doc.getElementById?.("compare-gpu-meta");
  const cpuMeta = doc.getElementById?.("compare-cpu-meta");
  const timingNote = doc.getElementById?.("compare-timing-note");
  const res = requestedRes || 1024;
  if (gpuTitle) {
    gpuTitle.textContent = activeGpu
      ? `GPU Compute · ${gpuActiveRes}² FFT`
      : `GPU Compute (${res}² requested · CPU fallback)`;
  }
  if (gpuMeta) {
    gpuMeta.textContent = activeGpu
      ? `WebGPU shared device · zero-readback${Number.isFinite(gpuStepMs) ? ` · ${gpuStepMs.toFixed(2)} ms` : ""}`
      : (effectiveReason || "WebGPU unavailable");
  }
  if (cpuMeta) {
    cpuMeta.textContent = `Rust CPU WASM · 256² ref${Number.isFinite(cpuStepMs) ? ` · ${cpuStepMs.toFixed(2)} ms` : ""}`;
  }
  if (timingNote) {
    const ratio = Math.round((res * res) / (256 * 256));
    timingNote.textContent = activeGpu
      ? `Active: WebGPU ${res}² (${ratio}× CPU 256² grid)`
      : "Fallback: WebGPU missing — CPU WASM renders both views cleanly";
  }
}

/** Renders the side-by-side CPU reference ocean pane onto `cpuCanvas`. */
export function renderCpuCompareFrame({ cpuCanvas, ocean, cpuExec, fallbackDims, drawFrame, unsupported }) {
  if (!cpuCanvas || !ocean || !cpuExec) return;
  const cw = Math.max(320, Math.round((cpuCanvas.clientWidth || fallbackDims[0]) * 1.0));
  const ch = Math.max(240, Math.round((cpuCanvas.clientHeight || fallbackDims[1]) * 1.0));
  if (cpuCanvas.width !== cw) cpuCanvas.width = cw;
  if (cpuCanvas.height !== ch) cpuCanvas.height = ch;
  ocean.uploadTextures(cpuExec);
  drawFrame(cpuExec, ocean.encode(cw, ch), unsupported);
}

/** Manages the GPU `GpuOceanSim` lifecycle, texture hand-off, and fallback state. */
export function createSeaGpuBridge({ exec, gpuCtx = null, waves, seed = 42, nowMs = () => performance.now() }) {
  let gpuHost = null;
  let gpuOcean = null;
  let gpuActiveRes = 0;
  let gpuFailedReason = null;
  let lastGpuStepMs = null;

  const isEligible = (state) => Boolean(
    gpuCtx?.backend === "gpu" &&
    gpuCtx.device &&
    exec?.backend === "webgpu" &&
    state.simMode !== "cpu" &&
    !gpuFailedReason,
  );

  async function ensureOcean(state) {
    if (!isEligible(state)) {
      if (gpuHost && exec) gpuHost.detachAllFrom(exec);
      return null;
    }
    const targetRes = state.gpuRes || 1024;
    try {
      if (!gpuHost) {
        gpuHost = new GpuSimHost(gpuCtx.device, {
          adapter: gpuCtx.adapter,
          adapterInfo: gpuCtx.adapterInfo,
        });
      }
      if (!gpuOcean || gpuActiveRes !== targetRes) {
        gpuOcean?.destroy?.();
        gpuOcean = await GpuOceanSim.create(gpuHost, { resolution: targetRes, cascades: 4, floatAtlas: true });
        gpuActiveRes = targetRes;
      }
      gpuOcean.initCascadesOnGpu({
        windSpeed: state.wind,
        windDir: 0.32,
        fetch: state.fetch,
        depth: state.depth,
        patchSizes: DEFAULT_CASCADE_SIZES_4,
        seed,
      });
      return gpuOcean;
    } catch (err) {
      gpuFailedReason = err?.message || String(err);
      gpuOcean?.destroy?.();
      gpuOcean = null;
      gpuHost?.detachAllFrom?.(exec);
      return null;
    }
  }

  function stepOrFallback(state, ocean, words, simTime) {
    if (isEligible(state) && gpuOcean) {
      const scale = extractOceanScale(words);
      const t0 = nowMs();
      gpuOcean.stepAll(simTime, {
        packAtlas: true,
        maxDispXz: scale.maxDispXz,
        maxHeight: scale.maxHeight,
        foamStrength: scale.foamStrength,
        timed: true,
      });
      lastGpuStepMs = Math.max(0.01, nowMs() - t0);
      const texIds = typeof ocean.textureIds === "function"
        ? ocean.textureIds()
        : {
            atlasTexId: waves.w?.waves_ocean_atlas_tex_id?.(ocean.handle) ?? 0,
            normalTexId: waves.w?.waves_ocean_normal_tex_id?.(ocean.handle) ?? 1,
            mrTexId: waves.w?.waves_ocean_roughness_tex_id?.(ocean.handle) ?? 2,
          };
      gpuOcean.bindToRenderer(exec, texIds);
      ocean.uploadFoamTexture?.(exec);
      return true;
    }
    gpuHost?.detachAllFrom?.(exec);
    ocean.uploadTextures(exec);
    return false;
  }

  return {
    ensureOcean,
    stepOrFallback,
    badgeState(state, cpuStepMs) {
      return {
        activeGpu: Boolean(isEligible(state) && gpuOcean),
        gpuActiveRes,
        requestedRes: state.gpuRes || 1024,
        simMode: state.simMode,
        compare: state.compare,
        gpuCtx,
        fallbackReason: gpuFailedReason,
        gpuStepMs: gpuHost?.lastGpuStepMs ?? lastGpuStepMs,
        cpuStepMs,
      };
    },
  };
}
