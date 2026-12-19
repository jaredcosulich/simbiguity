// worker-loop.js — worker-mode ocean initialization and interpolated display
// frame loop for the open sea and lakes demo.

import { startFrameLoop } from "../../js/frame-pacer.js";

/** Initializes a worker-backed ocean handle, uploads static meshes, and subscribes to updates. */
export async function initWorkerOceanState({
  ocean,
  state,
  camera,
  settleSeconds,
  measureCanvas,
  exec,
  activeCpuExec,
  onStateEntry,
}) {
  const [width, height] = measureCanvas();
  const snap = await ocean.init({
    weatherWind: state.weatherWind,
    shoreSlope: state.shoreSlope ?? 0,
    shoreZ: state.shoreZ ?? -12.0,
    camera,
    settleSeconds,
    width,
    height,
  });
  ocean.uploadMeshes(exec);
  if (activeCpuExec) ocean.uploadMeshes(activeCpuExec);
  const unsub = ocean.onState((entry) => onStateEntry(entry));
  return {
    simTime: snap?.simTime ?? settleSeconds,
    stepMs: snap?.stepMs > 0 ? snap.stepMs : null,
    unsub,
  };
}

/** Starts the display-rate interpolated frame loop paired with the ocean worker loop. */
export function startSeaWorkerLoop({
  ocean,
  pacer,
  measureCanvas,
  scheduleFrame,
  nowMs,
  isFrozen,
  draw,
}) {
  const [width, height] = measureCanvas();
  let lastRenderedSeq = -1;
  let lastAlpha = 1;
  const loop = startFrameLoop((_dt, _scale, timing) => {
    if (isFrozen() || !ocean?.isWorker) return false;
    const sample = ocean.sample(nowMs(), { interpolate: true });
    if (!sample?.commands?.length) return false;
    if (sample.seq === lastRenderedSeq && Math.abs(sample.alpha - lastAlpha) <= 0.01) return false;
    if (sample.curr?.stepMs > 0) timing.stepMs = sample.curr.stepMs;
    if (sample.curr?.encodeMs > 0) timing.encodeMs = sample.curr.encodeMs;
    lastRenderedSeq = sample.seq;
    lastAlpha = sample.alpha;
    draw(sample.commands);
    return true;
  }, pacer, { raf: scheduleFrame, now: nowMs });

  void ocean.startLoop({
    intervalMs: 1000 / 60,
    loopArgs: { dt: 1 / 60, width, height },
    immediate: true,
  });
  return loop;
}
