// controller.js — Ocean simulation lifecycle, orbit camera and animation loop
// for the open sea and lakes demo.

import { FramePacer, publishPacerProbe } from "../../js/frame-pacer.js";
import { syncControls } from "./controls.js";
import { createSeaGpuBridge, renderCpuCompareFrame, updateSeaSimBadge } from "./gpu-compute.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { PRESETS, stateFromHash } from "./state.js";
import { initWorkerOceanState, startSeaWorkerLoop } from "./worker-loop.js";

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

/** Pushes updated wave/weather parameters to either a worker or main-thread ocean. */
async function updateOceanHandleParams(ocean, state, measureCanvas, syncCamera) {
  ocean.setWeatherWind(state.weatherWind);
  ocean.setShore?.(state.shoreSlope ?? 0, state.shoreZ ?? -12.0);
  const params = { windSpeed: state.wind, depth: state.depth, fetch: state.fetch, hour: state.hour };
  if (ocean.isWorker) {
    const [width, height] = measureCanvas();
    await ocean.setParams({ ...params, shoreSlope: state.shoreSlope ?? 0, shoreZ: state.shoreZ ?? -12.0, width, height });
  } else {
    ocean.setParams(params);
    syncCamera();
  }
}

/** Schedules one deferred side-by-side CPU reference comparison draw. */
export function scheduleCpuCompare(ctrlRef, fallbackDims) {
  if (!ctrlRef.isComparing() || !ctrlRef.cpuCanvas || !ctrlRef.hasCpuExec() || ctrlRef.isScheduled()) return;
  ctrlRef.setScheduled(true);
  setTimeout(async () => {
    ctrlRef.setScheduled(false);
    const ocean = ctrlRef.getOcean();
    if (!ctrlRef.isComparing() || !ocean) return;
    renderCpuCompareFrame({
      cpuCanvas: ctrlRef.cpuCanvas,
      ocean,
      cpuExec: await ctrlRef.resolveCpuExec(),
      fallbackDims,
      drawFrame: ctrlRef.drawFrame,
      unsupported: ctrlRef.unsupported,
    });
  }, 0);
}

/** Instantiates a fresh WASM/worker ocean handle with weather, shore, camera and meshes applied. */
function createOceanHandle({ waves, state, seed, currentCamera, exec, activeCpuExec }) {
  const ocean = waves.ocean({ windSpeed: state.wind, depth: state.depth, fetch: state.fetch, hour: state.hour, seed });
  ocean.setWeatherWind(state.weatherWind);
  ocean.setShore?.(state.shoreSlope ?? 0, state.shoreZ ?? -12.0);
  if (!ocean.isWorker) {
    ocean.setCamera(currentCamera());
    ocean.uploadMeshes(exec);
    if (activeCpuExec) ocean.uploadMeshes(activeCpuExec);
  }
  return ocean;
}

/** Measures canvas, executes the ocean frame (GPU or CPU fallback), and updates readouts. */
function drawOceanView({
  doc, canvas, exec, ocean, state, simTime, lastCpuStepMs,
  gpuBridge, drawFrame, measureCanvas, unsupported, overrideWords, scheduleCompare,
}) {
  const [w, h] = measureCanvas();
  if (canvas.width !== w) canvas.width = w;
  if (canvas.height !== h) canvas.height = h;
  const words = overrideWords ?? ocean.encode(w, h);
  if (!words || words.length === 0) return;
  gpuBridge.stepOrFallback(state, ocean, words, simTime);
  drawFrame(exec, words, unsupported);
  scheduleCompare([w, h]);
  writeReadouts(doc, readoutText(ocean));
  updateSeaSimBadge(doc, gpuBridge.badgeState(state, lastCpuStepMs));
}

/** Runs initial ocean settle, GPU cascade setup, CPU comparison, and starts live playback. */
async function runSeaInitialize({
  buildOcean, advanceTo, gpuBridge, doc, stateRef, resolveCpuExec,
  ensureCpuExec, cpuCanvas, getActiveCpuExec, getOcean, measureCanvas,
  drawFrame, unsupported, draw, startLoop,
}) {
  buildOcean();
  await yieldTask();
  const state = stateRef();
  await advanceTo(state.fixedTime !== null ? state.fixedTime : 4.5);
  await gpuBridge.ensureOcean(stateRef());
  syncControls(doc, stateRef());
  await yieldTask();
  if (stateRef().compare && ensureCpuExec) { await resolveCpuExec(); await yieldTask(); }
  draw();
  const cpuExec = getActiveCpuExec();
  if (stateRef().compare && cpuCanvas && cpuExec) {
    await yieldTask();
    renderCpuCompareFrame({ cpuCanvas, ocean: getOcean(), cpuExec, fallbackDims: measureCanvas(), drawFrame, unsupported });
  }
  startLoop();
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
    if (state.fixedTime !== null) return;
    if (ocean?.isWorker) {
      stopWorkerLoop();
      workerLoop = startSeaWorkerLoop({ ocean, pacer, measureCanvas, scheduleFrame, nowMs, isFrozen: () => state.fixedTime !== null, draw });
      return;
    }
    runSeaLiveLoop({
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
  };

  return {
    get state() { return state; },
    isFrozen: () => state.fixedTime !== null,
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
