// controller.js — Ocean simulation lifecycle, orbit camera and animation loop
// for the open sea and lakes demo.

import { syncControls } from "./controls.js";
import { createSeaGpuBridge, renderCpuCompareFrame, updateSeaSimBadge } from "./gpu-compute.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { PRESETS, stateFromHash } from "./state.js";

const SETTLE_STEP = 0.25;
const DEG_TO_RAD = Math.PI / 180;

/** Yields once to the macrotask queue so the browser stays responsive during settle. */
export const yieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Steps `ocean` forward to `targetSeconds` in `SETTLE_STEP` chunks, yielding between batches. */
async function settleOceanHandle(ocean, targetSeconds, nowMs) {
  const steps = Math.max(1, Math.ceil(targetSeconds / SETTLE_STEP));
  const dt = targetSeconds / steps;
  let lastStepMs = null;
  for (let i = 0; i < steps; i++) {
    const t0 = nowMs();
    ocean.step(dt);
    lastStepMs = Math.max(0.01, nowMs() - t0);
    if ((i & 3) === 3) await yieldTask();
  }
  return { simTime: targetSeconds, lastStepMs };
}

/** Clamps an orbit/zoom update onto a copy of `state`. */
function applyOrbitDelta(state, dYawDeg, dPitchDeg) {
  return {
    ...state,
    yaw: state.yaw + dYawDeg * DEG_TO_RAD,
    pitch: Math.max(0.04, Math.min(1.3, state.pitch + dPitchDeg * DEG_TO_RAD)),
  };
}

/** Clamps a multiplicative zoom factor onto a copy of `state`. */
function applyZoomFactor(state, factor) {
  return { ...state, dist: Math.max(5.0, Math.min(80.0, state.dist * factor)) };
}

/** Starts the live `requestAnimationFrame` loop for an unfrozen sea controller. */
function runSeaLiveLoop({ isFrozen, hasOcean, stepOnce, scheduleFrame, nowMs }) {
  if (isFrozen()) return;
  let lastFrame = nowMs();
  const tick = (now) => {
    const dt = Math.min(0.05, Math.max(0, (now - lastFrame) / 1000));
    lastFrame = now;
    if (!isFrozen() && dt > 0 && hasOcean()) stepOnce(dt);
    if (!isFrozen()) scheduleFrame(tick);
  };
  scheduleFrame(tick);
}

/** Checks whether an `applyParams` patch requires re-initializing the GPU ocean cascades. */
function needsGpuOceanRebuild(rebuildPreset, prevRes, prevSim, state, patch) {
  return Boolean(
    rebuildPreset ||
    prevRes !== state.gpuRes ||
    prevSim !== state.simMode ||
    patch.wind !== undefined ||
    patch.depth !== undefined ||
    patch.fetch !== undefined,
  );
}

/**
 * Creates the sea demo controller managing the WASM ocean handle, camera,
 * readouts, parameter updates and live frame loop.
 */
export function createSeaController({
  doc, canvas, cpuCanvas = null, unsupported, exec, cpuExec = null, ensureCpuExec = null,
  gpuCtx = null, waves, drawFrame, measureCanvas, seed = 42,
  getHash = () => (typeof location !== "undefined" ? location.hash : ""),
  scheduleFrame = (cb) => requestAnimationFrame(cb),
  nowMs = () => performance.now(),
}) {
  let state = stateFromHash(getHash());
  let ocean = null;
  let simTime = 0;
  let lastCpuStepMs = null;
  let activeCpuExec = cpuExec;
  let cpuCompareScheduled = false;
  const gpuBridge = createSeaGpuBridge({ exec, gpuCtx, waves, seed, nowMs });

  async function resolveCpuExec() {
    if (activeCpuExec) return activeCpuExec;
    if (!ensureCpuExec) return null;
    activeCpuExec = await ensureCpuExec();
    if (activeCpuExec && ocean) ocean.uploadMeshes(activeCpuExec);
    return activeCpuExec;
  }

  function syncCamera() {
    if (!ocean) return;
    ocean.setCamera({ yaw: state.yaw, pitch: state.pitch, distance: state.dist, targetY: state.targetY });
  }

  function buildOcean() {
    if (ocean) ocean.free();
    simTime = 0;
    ocean = waves.ocean({ windSpeed: state.wind, depth: state.depth, fetch: state.fetch, hour: state.hour, seed });
    ocean.setWeatherWind(state.weatherWind);
    syncCamera();
    ocean.uploadMeshes(exec);
    if (activeCpuExec) ocean.uploadMeshes(activeCpuExec);
  }

  async function advanceTo(targetSeconds) {
    const res = await settleOceanHandle(ocean, targetSeconds, nowMs);
    simTime += res.simTime;
    lastCpuStepMs = res.lastStepMs;
  }

  function draw() {
    if (!ocean) return;
    const [w, h] = measureCanvas();
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    const words = ocean.encode(w, h);
    gpuBridge.stepOrFallback(state, ocean, words, simTime);
    drawFrame(exec, words, unsupported);

    if (state.compare && cpuCanvas && (activeCpuExec || ensureCpuExec) && !cpuCompareScheduled) {
      cpuCompareScheduled = true;
      setTimeout(async () => {
        cpuCompareScheduled = false;
        if (!state.compare || !ocean) return;
        const ce = await resolveCpuExec();
        renderCpuCompareFrame({ cpuCanvas, ocean, cpuExec: ce, fallbackDims: [w, h], drawFrame, unsupported });
      }, 0);
    }
    writeReadouts(doc, readoutText(ocean));
    updateSeaSimBadge(doc, gpuBridge.badgeState(state, lastCpuStepMs));
  }

  async function applyParams(patch, rebuildPreset = false) {
    const prevRes = state.gpuRes;
    const prevSim = state.simMode;
    state = { ...state, ...patch };
    if (rebuildPreset) {
      buildOcean();
      if (state.fixedTime !== null) await advanceTo(state.fixedTime);
    } else if (ocean) {
      ocean.setParams({ windSpeed: state.wind, depth: state.depth, fetch: state.fetch, hour: state.hour });
      ocean.setWeatherWind(state.weatherWind);
      syncCamera();
    }
    if (needsGpuOceanRebuild(rebuildPreset, prevRes, prevSim, state, patch)) {
      await gpuBridge.ensureOcean(state);
    }
    syncControls(doc, state);
    draw();
  }

  function orbit(dYawDeg, dPitchDeg) {
    state = applyOrbitDelta(state, dYawDeg, dPitchDeg);
    syncCamera();
  }

  function zoom(factor) {
    state = applyZoomFactor(state, factor);
    syncCamera();
  }

  const startLoop = () => runSeaLiveLoop({
    isFrozen: () => state.fixedTime !== null,
    hasOcean: () => Boolean(ocean),
    stepOnce: (dt) => {
      const t0 = nowMs();
      ocean.step(dt);
      lastCpuStepMs = Math.max(0.01, nowMs() - t0);
      simTime += dt;
      draw();
    },
    scheduleFrame,
    nowMs,
  });

  return {
    get state() { return state; },
    isFrozen: () => state.fixedTime !== null,
    draw,
    orbit,
    zoom,
    applyParams,
    selectPreset: (preset) => applyParams({ ...preset, fixedTime: state.fixedTime }, true),
    setGpuResolution: (gpuRes) => applyParams({ gpuRes }),
    toggleCompare: () => applyParams({ compare: !state.compare }),
    toggleCpuFallback: () => applyParams({ simMode: state.simMode === "cpu" ? "auto" : "cpu" }),
    toggleWeather: () => applyParams({ weatherWind: !state.weatherWind }),
    resetView: () => applyParams({ ...PRESETS.buoy, fixedTime: null }, true),
    handleHashChange: () => {
      state = stateFromHash(getHash());
      return applyParams(state, true);
    },
    async initialize() {
      buildOcean();
      await yieldTask();
      await advanceTo(state.fixedTime !== null ? state.fixedTime : 4.5);
      await gpuBridge.ensureOcean(state);
      syncControls(doc, state);
      await yieldTask();
      if (state.compare && ensureCpuExec) { await resolveCpuExec(); await yieldTask(); }
      draw();
      if (state.compare && cpuCanvas && activeCpuExec) {
        await yieldTask();
        renderCpuCompareFrame({ cpuCanvas, ocean, cpuExec: activeCpuExec, fallbackDims: measureCanvas(), drawFrame, unsupported });
      }
      startLoop();
    },
  };
}
