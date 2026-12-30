// controller.js — Ocean simulation lifecycle, orbit camera and animation loop
// for the open sea and lakes demo.

import { FramePacer, publishPacerProbe } from "../../js/frame-pacer.js";
import { syncControls } from "./controls.js";
import {
  applyOrbitDelta,
  applyZoomFactor,
  createOceanHandle,
  drawOceanView,
  needsGpuOceanRebuild,
  runSeaInitialize,
  scheduleCpuCompare,
  settleOceanHandle,
  startSeaPlayback,
  updateOceanHandleParams,
  yieldTask,
} from "./controller-helpers.js";
import { createSeaGpuBridge } from "./gpu-compute.js";
import { PRESETS, stateFromHash } from "./state.js";
import { initWorkerOceanState } from "./worker-loop.js";

export { scheduleCpuCompare, yieldTask };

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
  const pacer = new FramePacer();
  if (typeof globalThis.window === "object") publishPacerProbe(pacer);

  let state = stateFromHash(getHash());
  let ocean = null;
  let simTime = 0;
  let lastCpuStepMs = null;
  let activeCpuExec = cpuExec;
  let cpuCompareScheduled = false;
  let workerLoop = null;
  let unsubWorkerState = null;
  const gpuBridge = createSeaGpuBridge({ exec, gpuCtx, waves, seed, nowMs });

  const stopWorkerLoop = () => {
    if (workerLoop) { workerLoop.stop(); workerLoop = null; }
    if (ocean?.isWorker) void ocean.stopLoop().catch(() => {});
  };

  async function resolveCpuExec() {
    if (activeCpuExec) return activeCpuExec;
    if (!ensureCpuExec) return null;
    activeCpuExec = await ensureCpuExec();
    if (activeCpuExec && ocean) ocean.uploadMeshes(activeCpuExec);
    return activeCpuExec;
  }

  const currentCamera = () => ({ yaw: state.yaw, pitch: state.pitch, distance: state.dist, targetY: state.targetY });
  const syncCamera = () => { if (ocean) ocean.setCamera(currentCamera()); };

  function buildOcean() {
    stopWorkerLoop();
    if (unsubWorkerState) { unsubWorkerState(); unsubWorkerState = null; }
    if (ocean) ocean.free();
    simTime = 0;
    ocean = createOceanHandle({ waves, state, seed, currentCamera, exec, activeCpuExec });
  }

  async function initWorkerOcean(settleSeconds = 0) {
    if (!ocean?.isWorker) return;
    const res = await initWorkerOceanState({
      ocean, state, camera: currentCamera(), settleSeconds, measureCanvas, exec, activeCpuExec,
      onStateEntry: (entry) => {
        if (entry?.stepMs > 0) lastCpuStepMs = entry.stepMs;
        if (entry?.simTime !== undefined) simTime = entry.simTime;
        if (state.fixedTime !== null && entry?.commands?.length) draw(entry.commands);
      },
    });
    simTime = res.simTime;
    if (res.stepMs !== null) lastCpuStepMs = res.stepMs;
    unsubWorkerState = res.unsub;
  }

  async function advanceTo(targetSeconds) {
    if (ocean?.isWorker) { await initWorkerOcean(targetSeconds); return; }
    const res = await settleOceanHandle(ocean, targetSeconds, nowMs);
    simTime += res.simTime;
    lastCpuStepMs = res.lastStepMs;
  }

  const compareCtx = {
    isScheduled: () => cpuCompareScheduled,
    setScheduled: (v) => { cpuCompareScheduled = v; },
    isComparing: () => state.compare,
    getOcean: () => ocean,
    cpuCanvas,
    hasCpuExec: () => Boolean(activeCpuExec || ensureCpuExec),
    resolveCpuExec,
    drawFrame,
    unsupported,
  };

  function draw(overrideWords = null) {
    if (!ocean) return;
    drawOceanView({
      doc, canvas, exec, ocean, state, simTime, lastCpuStepMs,
      gpuBridge, drawFrame, measureCanvas, unsupported, overrideWords,
      scheduleCompare: (fallbackDims) => scheduleCpuCompare(compareCtx, fallbackDims),
    });
  }

  async function applyParams(patch, rebuildPreset = false) {
    const prevRes = state.gpuRes;
    const prevSim = state.simMode;
    state = { ...state, ...patch };
    if (rebuildPreset) {
      buildOcean();
      if (ocean?.isWorker) await initWorkerOcean(state.fixedTime ?? 0);
      else if (state.fixedTime !== null) await advanceTo(state.fixedTime);
    } else if (ocean) {
      await updateOceanHandleParams(ocean, state, measureCanvas, syncCamera);
    }
    if (needsGpuOceanRebuild(rebuildPreset, prevRes, prevSim, state, patch)) await gpuBridge.ensureOcean(state);
    syncControls(doc, state);
    draw();
    if (rebuildPreset && state.fixedTime === null) startLoop();
  }

  const startLoop = () => {
    workerLoop = startSeaPlayback({
      ocean, pacer, measureCanvas, scheduleFrame, nowMs,
      isFrozen: () => state.fixedTime !== null,
      stopWorkerLoop,
      onMainStep: (dt, stepMs) => { lastCpuStepMs = stepMs; simTime += dt; },
      draw,
    });
  };

  return {
    get state() { return state; },
    isFrozen: () => state.fixedTime !== null,
    stopLoop: () => { stopWorkerLoop(); state = { ...state, fixedTime: simTime }; },
    draw,
    orbit: (dYawDeg, dPitchDeg) => { state = applyOrbitDelta(state, dYawDeg, dPitchDeg); syncCamera(); },
    zoom: (factor) => { state = applyZoomFactor(state, factor); syncCamera(); },
    applyParams,
    selectPreset: (preset) => applyParams({ ...preset, fixedTime: state.fixedTime }, true),
    setGpuResolution: (gpuRes) => applyParams({ gpuRes }),
    toggleCompare: () => applyParams({ compare: !state.compare }),
    toggleCpuFallback: () => applyParams({ simMode: state.simMode === "cpu" ? "auto" : "cpu" }),
    toggleWeather: () => applyParams({ weatherWind: !state.weatherWind }),
    resetView: () => applyParams({ ...PRESETS.buoy, fixedTime: null }, true),
    handleHashChange: () => { state = stateFromHash(getHash()); return applyParams(state, true); },
    initialize: () => runSeaInitialize({
      buildOcean, advanceTo, gpuBridge, doc, stateRef: () => state, resolveCpuExec,
      ensureCpuExec, cpuCanvas, getActiveCpuExec: () => activeCpuExec, getOcean: () => ocean,
      measureCanvas, drawFrame, unsupported, draw, startLoop,
    }),
  };
}
