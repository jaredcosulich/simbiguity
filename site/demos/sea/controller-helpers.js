// controller-helpers.js — Pure lifecycle, camera, settle, parameter-update,
// and playback helpers composed by `createSeaController`.

import { syncControls } from "./controls.js";
import { renderCpuCompareFrame, updateSeaSimBadge } from "./gpu-compute.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { startSeaWorkerLoop } from "./worker-loop.js";

const SETTLE_STEP = 0.25;
const DEG_TO_RAD = Math.PI / 180;

/** Yields once to the macrotask queue so the browser stays responsive during settle. */
export const yieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Steps `ocean` forward to `targetSeconds` in `SETTLE_STEP` chunks, yielding between batches. */
export async function settleOceanHandle(ocean, targetSeconds, nowMs) {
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
export function applyOrbitDelta(state, dYawDeg, dPitchDeg) {
  return {
    ...state,
    yaw: state.yaw + dYawDeg * DEG_TO_RAD,
    pitch: Math.max(0.04, Math.min(1.3, state.pitch + dPitchDeg * DEG_TO_RAD)),
  };
}

/** Clamps a multiplicative zoom factor onto a copy of `state`. */
export function applyZoomFactor(state, factor) {
  return { ...state, dist: Math.max(5.0, Math.min(80.0, state.dist * factor)) };
}

/** Starts the live `requestAnimationFrame` loop for an unfrozen sea controller. */
export function runSeaLiveLoop({ isFrozen, hasOcean, stepOnce, scheduleFrame, nowMs }) {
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

/** Starts either the worker playback loop or main-thread rAF loop for the sea controller. */
export function startSeaPlayback({
  ocean, pacer, measureCanvas, scheduleFrame, nowMs, isFrozen, stopWorkerLoop,
  onMainStep, draw,
}) {
  if (isFrozen()) return null;
  if (ocean?.isWorker) {
    stopWorkerLoop();
    return startSeaWorkerLoop({ ocean, pacer, measureCanvas, scheduleFrame, nowMs, isFrozen, draw });
  }
  runSeaLiveLoop({
    isFrozen,
    hasOcean: () => Boolean(ocean),
    stepOnce: (dt) => {
      const t0 = nowMs();
      ocean.step(dt);
      onMainStep(dt, Math.max(0.01, nowMs() - t0));
      draw();
    },
    scheduleFrame,
    nowMs,
  });
  return null;
}

/** Checks whether an `applyParams` patch requires re-initializing the GPU ocean cascades. */
export function needsGpuOceanRebuild(rebuildPreset, prevRes, prevSim, state, patch) {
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
export async function updateOceanHandleParams(ocean, state, measureCanvas, syncCamera) {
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
export function createOceanHandle({ waves, state, seed, currentCamera, exec, activeCpuExec }) {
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
export function drawOceanView({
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
export async function runSeaInitialize({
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
