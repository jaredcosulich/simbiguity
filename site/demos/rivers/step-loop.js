// step-loop.js — viewport render and paced live animation loop helpers for the 3D Rivers demo.

import { flushAndAwaitFence } from "../../js/gl-pace.js";
import { readoutTextFor } from "./format.js";
import { renderProfileCanvas } from "./render.js";

/**
 * Renders one 3D river viewport frame, syncing dirty meshes/textures, updating
 * readouts, GPU badge, and the longitudinal profile canvas.
 */
export function renderRiverViewport({
  canvas,
  profileCanvas,
  api,
  exec,
  snapshot,
  uploadedVersion,
  dpr,
  readouts,
  lastStepMs,
  gpuBridge,
  computeCanvasDims,
  syncSceneAssets,
}) {
  const [w, h] = computeCanvasDims(canvas, dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const nextVersion = syncSceneAssets(api, exec, uploadedVersion);
  const words = api.renderFrame(w, h);
  const finish = () => {
    readouts.show(readoutTextFor(snapshot.readouts, lastStepMs));
    gpuBridge.updateBadge(snapshot, lastStepMs);
    if (profileCanvas) renderProfileCanvas(profileCanvas, snapshot);
    return nextVersion;
  };
  if (words.length > 0 && typeof exec.executePaced === "function") {
    return exec.executePaced(words).then(async () => {
      if (exec.gl) await flushAndAwaitFence(exec.gl);
      return finish();
    });
  }
  if (words.length > 0) exec.execute(words, w, h, 1.0);
  return finish();
}

/**
 * Manages the timed automatic simulation stepping loop for the 3D Rivers
 * controller, pacing async GPU draws cleanly across scene rebuilds.
 */
export function createRiverStepLoop({
  win,
  isPaced,
  stepDt,
  intervalMs,
  isPaused,
  getSnapshot,
  getBuildGen,
  onStep,
  draw,
}) {
  let stepTimer = null;
  let stepInFlight = false;
  const yieldTurn = () => new Promise((r) => setTimeout(r, 0));

  const clear = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const runOneStep = () => {
    stepTimer = null;
    if (isPaused() || !getSnapshot() || stepInFlight) return;
    const gen = getBuildGen();
    onStep(stepDt);
    if (!isPaced) {
      draw();
      if (!isPaused()) {
        stepTimer = win.setTimeout(runOneStep, intervalMs);
      }
      return;
    }
    stepInFlight = true;
    void Promise.resolve(draw())
      .then(() => yieldTurn())
      .finally(() => {
        stepInFlight = false;
        if (gen === getBuildGen() && !isPaused() && getSnapshot()) {
          stepTimer = win.setTimeout(runOneStep, intervalMs);
        }
      });
  };

  const schedule = () => {
    clear();
    if (!isPaused() && getSnapshot()) {
      stepTimer = win.setTimeout(runOneStep, intervalMs);
    }
  };

  return { clear, schedule };
}
