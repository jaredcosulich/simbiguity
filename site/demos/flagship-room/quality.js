// quality.js — Flagship room adaptive quality-ladder synchronization,
// deterministic hash replay for scenarios, and boot performance marks.

import { isSoftwareExecutor } from "../../js/renderer-select.js";
import {
  settleDemoRtGi,
  settleDemoRtGiProgressive,
  shouldBlockOnGiSettle,
} from "../../js/wgpu-gi-demo.js";
import { syncIndirectReadout, writeReadouts } from "./controls.js";
import { replayMotionFrames, warmUpscalerHistory } from "./scene-assets.js";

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
export function syncQualityToExecutor(
  doc,
  exec,
  view,
  state,
  forceProbes,
  { allowStillRtGi = false } = {},
) {
  const r = view.readouts();
  const effectiveUseProbes = Boolean(r.useProbeGi) && !allowStillRtGi;
  if (exec?.backend === "webgpu") {
    exec.setGiQuality?.({ giScale: r.giScale ?? 1.0, giSamples: r.giSamples ?? 1.0 });
    if (!forceProbes && !state.baked) {
      const wantRtGi = !effectiveUseProbes;
      if (typeof exec.setRtGiEnabled === "function" && Boolean(exec.rtGiEnabled) !== wantRtGi) {
        if (!wantRtGi && typeof view.bakeProbes === "function") {
          Promise.resolve(view.bakeProbes()).catch(() => {});
        }
        exec.setRtGiEnabled(wantRtGi);
      }
    }
  }
  syncIndirectReadout(doc, state, exec, allowStillRtGi ? { ...r, useProbeGi: false } : r);
  return r;
}

/**
 * Replays optional deterministic `#govWalk=<ms>,<frames>&govCalm=<ms>,<frames>&govStill=<ms>,<frames>`
 * frame-time sequences so captures reproduce still→walk transitions, walking overload,
 * calm walking climb-back, and still-camera recovery without wall-clock jitter.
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
  if (replay.calm) {
    for (let i = 0; i < replay.calm.frames; i++) {
      view.step(1, 0, 1 / 60);
      view.reportFrameMs(replay.calm.ms);
      lastMs = replay.calm.ms;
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
 * Tracks the active progressive RT GI settle handle and dispatches blocking
 * (`#giFrames=N`) vs progressive background settle runs with cancellation.
 */
export function createGiSettleController({
  exec,
  draw,
  settleStep = draw,
  loc = globalThis.location,
  onStage = null,
  settleRtGi = settleDemoRtGi,
  settleRtGiProgressive = settleDemoRtGiProgressive,
}) {
  let active = null;
  function cancel() {
    active?.cancel?.();
    active = null;
  }
  function replace(handle) {
    if (active && active !== handle) active.cancel?.();
    active = handle ?? null;
    return active;
  }
  async function start(opts = {}) {
    cancel();
    if (shouldBlockOnGiSettle(loc)) {
      await settleRtGi(exec, draw, { location: loc, ...opts });
      return null;
    }
    const handle = settleRtGiProgressive(exec, settleStep, {
      location: loc,
      ...opts,
      onProgress: ({ completed, total }) => onStage?.("settling-gi", { completed, total }),
      onDone: (res) => {
        opts.onDone?.(res);
        onStage?.("ready");
      },
    });
    return replace(handle);
  }
  return { cancel, replace, start, isActive: () => Boolean(active?.isActive?.()) };
}

/**
 * Runs the initial first-picture draw, emits `flagship:first-picture`, marks
 * `dataset.ready = "true"` and emits `flagship:ready`, starts progressive
 * surface streaming, and settles RT GI progressively in the background (or
 * blocks before `dataset.ready` when `#giFrames=N` is explicitly requested).
 */
export async function finishInitialFlagshipBoot({
  doc,
  exec,
  view,
  state,
  canvas,
  lockedScale,
  forceProbes,
  allowStillRtGi = false,
  govReplay,
  motionReplay = null,
  getLastFrameMs,
  setLastFrameMs,
  drawSync,
  draw,
  settleStep = draw,
  surfaces,
  loc = globalThis.location,
  settleRtGi = settleDemoRtGi,
  settleRtGiProgressive = settleDemoRtGiProgressive,
  onSettleHandle = null,
  onStage = null,
  warmHistory = warmUpscalerHistory,
  replayMotion = replayMotionFrames,
  writeReadoutsFn = writeReadouts,
  perf = globalThis.performance,
}) {
  const replayedMs = state.mode === "room" ? replayGovernorHash(view, govReplay) : 0;
  if (replayedMs > 0 && typeof view.refreshReadouts === "function") {
    await view.refreshReadouts();
  }
  onStage?.("first-frame");
  await (drawSync && isSoftwareExecutor(exec) ? drawSync() : (draw ? draw() : drawSync()));
  markPerformance("flagship:first-picture", perf);
  if (replayedMs > 0) {
    setLastFrameMs(replayedMs);
    const readouts = syncQualityToExecutor(doc, exec, view, state, forceProbes, { allowStillRtGi });
    writeReadoutsFn(doc, readouts, replayedMs);
  }
  const skipSettle = state.baked || (Boolean(view.readouts().useProbeGi) && !allowStillRtGi);
  if (shouldBlockOnGiSettle(loc)) {
    if (!skipSettle && exec?.isRtGiFrameActive?.()) onStage?.("settling-gi");
    await settleRtGi(exec, draw, {
      skip: skipSettle,
      alreadyRendered: true,
      location: loc,
    });
    if (!motionReplay) {
      await warmHistory(exec, view, canvas, lockedScale, () =>
        writeReadoutsFn(doc, view.readouts(), getLastFrameMs()),
      );
    }
    await replayMotion(exec, view, canvas, motionReplay, false, () =>
      writeReadoutsFn(doc, view.readouts(), getLastFrameMs()),
    );
    if (replayedMs > 0) {
      const readouts = syncQualityToExecutor(doc, exec, view, state, forceProbes, { allowStillRtGi });
      writeReadoutsFn(doc, readouts, replayedMs);
    }
    doc.body.dataset.ready = "true";
    doc.body.dataset.giSettled = "true";
    markPerformance("flagship:ready", perf);
    onStage?.("ready");
    surfaces.start();
    return null;
  }

  if (!motionReplay) {
    await warmHistory(exec, view, canvas, lockedScale, () =>
      writeReadoutsFn(doc, view.readouts(), getLastFrameMs()),
    );
  }
  await replayMotion(exec, view, canvas, motionReplay, false, () =>
    writeReadoutsFn(doc, view.readouts(), getLastFrameMs()),
  );
  if (replayedMs > 0) {
    const readouts = syncQualityToExecutor(doc, exec, view, state, forceProbes);
    writeReadoutsFn(doc, readouts, replayedMs);
  }
  doc.body.dataset.ready = "true";
  markPerformance("flagship:ready", perf);
  surfaces.start();

  const willSettle = !skipSettle && Boolean(exec?.isRtGiFrameActive?.());
  if (willSettle) {
    doc.body.dataset.giSettled = "settling";
    onStage?.("settling-gi");
  } else {
    doc.body.dataset.giSettled = "true";
    onStage?.("ready");
  }
  const handle = settleRtGiProgressive(exec, settleStep, {
    skip: skipSettle,
    alreadyRendered: true,
    location: loc,
    onProgress: ({ completed, total }) => onStage?.("settling-gi", { completed, total }),
    onDone: ({ cancelled }) => {
      if (doc?.body?.dataset) {
        doc.body.dataset.giSettled = cancelled ? "cancelled" : "true";
      }
      if (!cancelled && willSettle) markPerformance("flagship:gi-settled", perf);
      onStage?.("ready");
    },
  });
  onSettleHandle?.(handle);
  return handle;
}
