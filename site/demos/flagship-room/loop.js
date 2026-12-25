// loop.js — pure-of-DOM-globals initial adaptation replay and rAF loop
// controller for the Flagship Period Room demo.

import { combineMoveVectors } from "../../js/touch-walk.js";
import {
  MAX_CONSECUTIVE_ERROR_REDRAWS,
  createGpuErrorRecovery,
} from "./gpu-error-recovery.js";
import { walkAxes } from "./state.js";

export { MAX_CONSECUTIVE_ERROR_REDRAWS };

/** EV change per frame below which idle auto-exposure adaptation stops looping. */
export const ADAPT_STOP_DELTA_EV = 5e-4;

/** Returns `true` when the quality governor is below its ceiling rung and still recovering. */
export function needsQualityRecovery(readouts, ceilingCode = 0) {
  if (!readouts) return false;
  const ceiling = Number.isFinite(ceilingCode) ? Math.max(0, Math.round(ceilingCode)) : 0;
  if (typeof readouts.qualityRungCode === "number") {
    if (readouts.qualityRungCode > ceiling) return true;
    if (ceiling > 0) return false;
  }
  return ceiling === 0 && typeof readouts.qualityRung === "string" && readouts.qualityRung !== "full";
}

/**
 * Replays an optional `#preset=X&to=Y&adapt=S` preset switch and deterministic
 * eye-adaptation advance so deep-linked scenarios capture exact mid-adaptation
 * moments without waiting on wall-clock time.
 */
export function advanceInitialAdaptation(view, state) {
  if (state.mode !== "room") return false;
  let switched = false;
  if (state.to && state.to !== state.preset) {
    view.setPreset(state.to);
    state.preset = state.to;
    switched = true;
  }
  if (state.adapt > 0) {
    let rem = state.adapt;
    while (rem > 0) {
      const step = Math.min(rem, rem > 5 ? 1.0 : 0.05);
      view.stepExposure(step);
      rem -= step;
    }
  }
  return switched;
}

/**
 * Creates the Flagship Room demo's requestAnimationFrame loop controller.
 * Drives walking, curtain breeze, live eye-adaptation stepping after a
 * lighting preset change, and automatic recovery redraws on WebGPU
 * `uncapturederror` events, stopping the loop once motion and exposure settle.
 *
 * When `requestFrame` is provided (wired to `createFrameScheduler.requestRedraw`),
 * each tick runs as that frame's `beforeDraw` hook so stepping and drawing
 * happen inside one animation frame rather than across two.
 */
export function createFlagshipLoop({
  getView,
  getState,
  getLastFrameMs,
  keys,
  getTouchVector = null,
  getQualityCeilingCode = () => 0,
  draw,
  requestFrame = null,
  onBreezeRefit = null,
  onSyncGiTelemetry = null,
  breezeRefitInterval = 2,
  now = () => performance.now(),
  raf = (fn) => requestAnimationFrame(fn),
  device = null,
  onGpuError = null,
  maxErrorRedraws = MAX_CONSECUTIVE_ERROR_REDRAWS,
}) {
  let lastTime = now();
  let loopRunning = false;
  let animateCurtain = false;
  let adapting = false;
  let breezeTicks = 0;
  const refitStride = Math.max(1, Math.round(breezeRefitInterval) || 2);
  const singleRaf = typeof requestFrame === "function";

  function scheduleNext() {
    if (singleRaf) requestFrame(tick);
    else raf(tick);
  }

  function startLoop() {
    if (loopRunning) return;
    loopRunning = true;
    lastTime = now();
    scheduleNext();
  }

  const errorRecovery = createGpuErrorRecovery({
    device,
    onGpuError,
    maxErrorRedraws,
    onRequestRedraw: startLoop,
  });

  function continueLoop() {
    if (!singleRaf) void draw();
    scheduleNext();
  }

  function tick(ts) {
    const frameTs = typeof ts === "number" && Number.isFinite(ts) ? ts : now();
    const dt = Math.min(0.1, Math.max(0, (frameTs - lastTime) / 1000));
    lastTime = frameTs;
    const view = getView();
    const state = getState();
    const [keyFwd, keyStr] = walkAxes(keys);
    const touch = getTouchVector ? getTouchVector() : null;
    const [fwd, str] = combineMoveVectors(keyFwd, keyStr, touch?.forward ?? 0, touch?.strafe ?? 0);
    const walking = fwd !== 0 || str !== 0;
    const breezeRunning = animateCurtain && state.mode === "room";
    if (walking || breezeRunning) {
      errorRecovery.noteActiveFrame();
      view.step(fwd, str, dt);
      if (breezeRunning) {
        breezeTicks += 1;
        if (onBreezeRefit && (breezeTicks - 1) % refitStride === 0) onBreezeRefit();
      }
      const frameMs = getLastFrameMs();
      if (frameMs > 0) view.reportFrameMs(frameMs);
      onSyncGiTelemetry?.();
      continueLoop();
      return;
    }
    const readouts = view.readouts();
    if (state.mode === "room" && needsQualityRecovery(readouts, getQualityCeilingCode())) {
      errorRecovery.noteActiveFrame();
      view.step(0, 0, dt > 0 ? dt : 1 / 60);
      const frameMs = getLastFrameMs();
      view.reportFrameMs(frameMs > 0 ? frameMs : 16.0);
      onSyncGiTelemetry?.();
      continueLoop();
      return;
    }
    onSyncGiTelemetry?.();
    if (adapting && state.mode === "room" && dt > 0) {
      errorRecovery.noteActiveFrame();
      const beforeEv = readouts?.ev100 ?? view.readouts().ev100;
      const stepRes = view.stepExposure(dt);
      const finishAdapt = () => {
        const afterEv = view.readouts().ev100;
        if (Math.abs(afterEv - beforeEv) > ADAPT_STOP_DELTA_EV) {
          continueLoop();
          return;
        }
        adapting = false;
        if (!singleRaf) void draw();
        loopRunning = false;
      };
      if (stepRes && typeof stepRes.then === "function") {
        return singleRaf ? stepRes.then(finishAdapt) : void stepRes.then(finishAdapt);
      }
      finishAdapt();
      return;
    }
    if (errorRecovery.consumeRedraw()) {
      if (!singleRaf) void draw();
      loopRunning = false;
      return;
    }
    loopRunning = false;
  }

  return {
    tick,
    startLoop,
    setAdapting(next) {
      adapting = Boolean(next);
      if (adapting) startLoop();
    },
    toggleBreeze() {
      animateCurtain = !animateCurtain;
      breezeTicks = 0;
      if (animateCurtain) startLoop();
      return animateCurtain;
    },
    isBreezeActive: () => animateCurtain,
    isRunning: () => loopRunning,
    gpuErrors: () => errorRecovery.count(),
    markDirty: () => errorRecovery.markDirty(),
    dispose: () => errorRecovery.dispose(),
  };
}
