// quality.js — Flagship room adaptive quality-ladder synchronization,
// deterministic hash replay for scenarios, and boot performance marks.

import { settleDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { writeReadouts } from "./controls.js";
import { warmUpscalerHistory } from "./scene-assets.js";
import { indirectLightLabel } from "./state.js";

/** Emits a Performance API mark when supported in the current environment. */
export function markPerformance(name, perf = globalThis.performance) {
  if (typeof perf?.mark === "function") {
    perf.mark(name);
    return true;
  }
  return false;
}

/**
 * Syncs the active WASM quality-ladder rung into the WebGPU executor (GI scale,
 * GI sample factor, and RT-GI vs probe-GI safety-net toggle) and refreshes `#r-indirect`.
 */
export function syncQualityToExecutor(doc, exec, view, state, forceProbes) {
  const r = view.readouts();
  if (exec?.backend === "webgpu") {
    exec.setGiQuality?.({ giScale: r.giScale ?? 1.0, giSamples: r.giSamples ?? 1.0 });
    if (!forceProbes && !state.baked) {
      const wantRtGi = !r.useProbeGi;
      if (typeof exec.setRtGiEnabled === "function" && Boolean(exec.rtGiEnabled) !== wantRtGi) {
        if (!wantRtGi && typeof view.bakeProbes === "function") {
          Promise.resolve(view.bakeProbes()).catch(() => {});
        }
        exec.setRtGiEnabled(wantRtGi);
      }
    }
  }
  const indReadout = doc?.getElementById?.("r-indirect");
  if (indReadout) {
    indReadout.textContent = indirectLightLabel(state, exec, r);
  }
  return r;
}

/**
 * Replays optional deterministic `#govWalk=<ms>,<frames>&govStill=<ms>,<frames>`
 * frame-time sequences so captures reproduce walking overload, probe-GI fallback,
 * and still-camera recovery without wall-clock jitter.
 */
export function replayGovernorHash(view, replay) {
  if (!replay) return 0;
  let lastMs = 0;
  if (replay.walk) {
    for (let i = 0; i < replay.walk.frames; i++) {
      view.step(1, 0, 1 / 60);
      view.reportFrameMs(replay.walk.ms);
      lastMs = replay.walk.ms;
    }
  }
  if (replay.still) {
    for (let i = 0; i < replay.still.frames; i++) {
      view.step(0, 0, 1 / 60);
      view.reportFrameMs(replay.still.ms);
      lastMs = replay.still.ms;
    }
  }
  return lastMs;
}

/**
 * Runs the initial first-picture draw, emits `flagship:first-picture`, settles
 * RT GI & upscaler history, marks `dataset.ready = "true"`, emits `flagship:ready`,
 * and starts progressive surface streaming.
 */
export async function finishInitialFlagshipBoot({
  doc,
  exec,
  view,
  state,
  canvas,
  lockedScale,
  forceProbes,
  govReplay,
  getLastFrameMs,
  setLastFrameMs,
  drawSync,
  draw,
  surfaces,
  settleRtGi = settleDemoRtGi,
  warmHistory = warmUpscalerHistory,
  writeReadoutsFn = writeReadouts,
  perf = globalThis.performance,
}) {
  const replayedMs = state.mode === "room" ? replayGovernorHash(view, govReplay) : 0;
  if (replayedMs > 0 && typeof view.refreshReadouts === "function") {
    await view.refreshReadouts();
  }
  await drawSync();
  markPerformance("flagship:first-picture", perf);
  if (replayedMs > 0) {
    setLastFrameMs(replayedMs);
    const readouts = syncQualityToExecutor(doc, exec, view, state, forceProbes);
    writeReadoutsFn(doc, readouts, replayedMs);
  }
  await settleRtGi(exec, draw, {
    skip: state.baked || Boolean(view.readouts().useProbeGi),
    alreadyRendered: true,
  });
  await warmHistory(exec, view, canvas, lockedScale, () =>
    writeReadoutsFn(doc, view.readouts(), getLastFrameMs()),
  );
  if (replayedMs > 0) {
    const readouts = syncQualityToExecutor(doc, exec, view, state, forceProbes);
    writeReadoutsFn(doc, readouts, replayedMs);
  }
  doc.body.dataset.ready = "true";
  markPerformance("flagship:ready", perf);
  surfaces.start();
}
