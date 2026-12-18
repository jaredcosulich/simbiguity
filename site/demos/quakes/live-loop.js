// live-loop.js — live simulation animation scheduler for the 3D Earthquakes
// demo (interpolated display loop in worker mode, interval ticking on main thread).

import { startFrameLoop } from "../../js/frame-pacer.js";
import { stepAnimationFrame } from "./scene-controller.js";

/**
 * Coordinates starting and stopping live animation for the Quakes demo across
 * both worker mode (`startFrameLoop` + `engine.startLoop`) and main-thread mode.
 */
export function createQuakesLiveLoop({
  engine,
  viewport,
  pacer,
  getState,
  getSnap,
  setSnap,
  draw,
  drawHud,
  intervalMs = 380,
}) {
  let stepTimer = null;
  let frameLoop = null;
  let lastRenderedSeq = -1;
  let lastHudSeq = -1;
  let lastAlpha = 1;

  const stop = () => {
    if (stepTimer !== null) {
      window.clearTimeout(stepTimer);
      stepTimer = null;
    }
    if (frameLoop) {
      frameLoop.stop();
      frameLoop = null;
    }
    if (engine.isWorker) void engine.stopLoop().catch(() => {});
  };

  async function tickMainThread() {
    stepTimer = null;
    const state = getState();
    if (!state.play) return;
    setSnap(await stepAnimationFrame(engine, state, getSnap()));
    await draw();
    if (getState().play) scheduleNext();
  }

  function scheduleNext() {
    stop();
    const state = getState();
    if (!state.play) return;
    if (engine.isWorker) {
      const [width, height] = viewport.measureViewport();
      lastRenderedSeq = -1;
      lastHudSeq = -1;
      lastAlpha = 1;
      frameLoop = startFrameLoop((_dt, _scale, timing) => {
        if (!getState().play) return false;
        const sample = engine.sample(performance.now(), { interpolate: true });
        if (!sample?.commands?.length) return false;
        if (sample.seq === lastRenderedSeq && Math.abs(sample.alpha - lastAlpha) <= 0.01) return false;
        if (sample.curr?.stepMs > 0) timing.stepMs = sample.curr.stepMs;
        if (sample.curr?.encodeMs > 0) timing.encodeMs = sample.curr.encodeMs;
        if (viewport.drawInFlight) return false;
        lastRenderedSeq = sample.seq;
        lastAlpha = sample.alpha;
        void viewport.renderFrame(sample.commands);
        if (sample.seq !== lastHudSeq && sample.curr?.meta) {
          lastHudSeq = sample.seq;
          const nextSnap = engine.unpackEntry(sample.curr);
          if (nextSnap) {
            setSnap(nextSnap);
            setTimeout(() => drawHud(nextSnap), 0);
          }
        }
        return true;
      }, pacer);
      void engine.startLoop({
        intervalMs,
        loopArgs: { scene: state.scene, magnitude: state.magnitude, width, height },
        immediate: false,
      });
      return;
    }
    stepTimer = window.setTimeout(tickMainThread, intervalMs);
  }

  return { stop, scheduleNext };
}
