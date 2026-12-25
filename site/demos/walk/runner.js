// runner.js — the walk demo's state replay and animation-loop controller.
// Pure of DOM globals so every branch (prop settling, idle skipping, hash
// preservation, slow software-WebGL yielding) is unit-tested in Node.

import { afterSteps, frameIntent, NO_AUTO } from "./controls.js";
import { SETTLE_STEPS, STEP } from "./state.js";

/** Initial physics steps run to settle loose props on a bare starting view. */
export const INITIAL_SETTLE_STEPS = 32;

/** Idle frames waited after user motion stops before saving the URL hash. */
export const IDLE_SAVE_FRAMES = 30;

/** Frame-cost threshold (ms) above which the loop yields to the compositor. */
export const SLOW_FRAME_MS = 50;

/** Whether the walker or any prop is currently moving. */
export function isWalkMoving(readouts) {
  return !readouts.grounded
    || readouts.speed > 1e-4
    || Math.abs(readouts.verticalSpeed) > 1e-4
    || readouts.moving > 0;
}

/**
 * Puts the walker where `state` says and replays its walk, step by step.
 * @param {object} walk WASM walk controller instance
 * @param {object} state parsed hash state from `stateFromHash`
 * @param {(wet: number) => void} setWet updates ramp wetness and its slider
 */
export function applyWalkState(walk, state, setWet) {
  const { x, y, z, yaw, pitch } = state.at;
  walk.resetProps();
  walk.setPose(x, y, z, yaw, pitch);
  setWet(state.wet ?? 0);
  if (state.steps === 0 && !state.push && !(state.wet > 0)) {
    for (let i = 0; i < INITIAL_SETTLE_STEPS; i++) walk.advance(STEP);
  } else {
    walk.advance(0);
  }
  if (state.push) walk.push();
  walk.setInput(state.walk, 0);
  for (let i = 0; i < state.steps; i++) walk.advance(STEP);
  walk.setInput(0, 0);
  if (state.then) {
    for (let i = 0; i < SETTLE_STEPS; i++) walk.advance(STEP);
    const t = state.then;
    walk.setPose(t.x, t.y, t.z, t.yaw, t.pitch);
    walk.advance(0);
  }
  if (typeof walk.stepExposure === "function") walk.stepExposure(5.0);
}

/**
 * Creates the walk demo's frame-loop controller.
 * Skips redundant redraws while everything is at rest, saves the pose to the
 * URL hash only after user-driven motion settles, and yields briefly after
 * slow software-WebGL frames so the compositor never starves.
 */
export function createWalkLoop({
  walk,
  draw,
  remember,
  held,
  getTouchVector = null,
  onSoundFrame = null,
  raf = (fn) => requestAnimationFrame(fn),
  yieldFrame = (fn) => setTimeout(() => requestAnimationFrame(fn), 16),
  onVsync = null,
}) {
  let dirty = true;
  let auto = NO_AUTO;
  let last = 0;
  let idle = 0;
  let userMoved = false;
  let lastDrawnEv = NaN;

  function tick(now) {
    onVsync?.(now);
    const intervalMs = last ? now - last : null;
    const dt = last ? Math.min(0.1, intervalMs / 1000) : STEP;
    const exposureDt = last ? Math.min(5.0, Math.max(0, intervalMs / 1000)) : STEP;
    last = now;
    const readouts = walk.readouts();
    const touch = getTouchVector ? getTouchVector() : null;
    const touchMoving = Boolean(touch && (touch.forward !== 0 || touch.strafe !== 0));
    const active = dirty || held.size > 0 || touchMoving || auto.steps > 0 || isWalkMoving(readouts);
    let costMs = 0;
    if (active) {
      const intent = frameIntent(held, auto, touch);
      if (intent.turn) walk.look(intent.turn * dt, 0);
      walk.setInput(intent.forward, intent.strafe);
      auto = afterSteps(intent.auto, walk.advance(dt));
      costMs = draw(intervalMs);
      const after = walk.readouts();
      lastDrawnEv = after.ev100;
      onSoundFrame?.(after, dt);
      dirty = false;
    } else {
      onSoundFrame?.(readouts, dt);
      if (exposureDt > 0 && typeof walk.stepExposure === "function") {
        walk.stepExposure(exposureDt);
        const afterEv = walk.readouts().ev100;
        if (Number.isFinite(afterEv)) {
          if (!Number.isFinite(lastDrawnEv)) lastDrawnEv = readouts.ev100;
          if (Math.abs(afterEv - lastDrawnEv) >= 0.02) {
            costMs = draw(intervalMs);
            lastDrawnEv = afterEv;
          }
        }
      }
    }
    idle = active ? 0 : idle + 1;
    if (userMoved && idle === IDLE_SAVE_FRAMES) {
      remember();
      userMoved = false;
    }
    if (costMs > SLOW_FRAME_MS) {
      yieldFrame(tick);
    } else {
      raf(tick);
    }
  }

  return {
    tick,
    markDirty() { dirty = true; },
    markUserMoved() { dirty = true; userMoved = true; },
    setAuto(next) { auto = next; dirty = true; },
    resetAuto() { auto = NO_AUTO; dirty = true; },
    clearDirty() { dirty = false; },
  };
}
