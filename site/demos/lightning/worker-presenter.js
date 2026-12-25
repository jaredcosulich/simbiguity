// worker-presenter.js — Canvas dimension clamping, ResizeObserver binding, and
// WebGL2 worker snapshot presentation for the 3D storm lightning demo.

import { readoutTextFor } from "./format.js";
import { resizeCanvas } from "./render.js";

/** Computes clamped WebGL2 backing-buffer dimensions for `canvas`. */
export function computeCanvasDims(canvas, dpr = 1) {
  const cssW = canvas.clientWidth || 640;
  const cssH = canvas.clientHeight || 480;
  const scale = Math.min(dpr || 1, 1.5);
  const maxW = 960;
  const effScale = cssW * scale > maxW ? maxW / cssW : scale;
  return [
    Math.max(320, Math.round(cssW * effScale)),
    Math.max(240, Math.round(cssH * effScale)),
  ];
}

/** Observes `canvas` layout changes and invokes `onResize(w, h)` when ready. */
export function bindViewportResize(canvas, onResize, hasSnapshot) {
  if (typeof ResizeObserver === "undefined") return;
  new ResizeObserver(() => {
    if (!hasSnapshot()) return;
    const [w, h] = computeCanvasDims(canvas, window.devicePixelRatio || 1);
    if (w !== canvas.width || h !== canvas.height) {
      onResize(w, h);
    }
  }).observe(canvas);
}

/**
 * Presents worker-encoded lightning snapshots on `exec`, uploading the 3D
 * cloud volume once, flushing incremental bolt meshes/textures, and pacing
 * software-renderer draw command batches while keeping first-paint synchronous.
 */
export function createLightningWorkerPresenter({
  canvas,
  exec,
  worker,
  readouts,
  softwareRenderer = false,
  getScene,
  getDpr = () => (typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1),
}) {
  let uploadedCloudVolume = false;
  let drawInFlight = false;
  let lastElapsedMs = null;

  function present(snap, { sync = false } = {}) {
    if (!snap || snap.empty) return null;
    if (softwareRenderer && drawInFlight && !sync) return null;
    if (snap.stepMs > 0) lastElapsedMs = snap.stepMs;
    if (!uploadedCloudVolume && snap.cloudVolume && snap.buffers?.cloudVolume) {
      const sz = snap.cloudVolume.size;
      exec.uploadVolume(0, sz, sz, sz, snap.buffers.cloudVolume, true);
      uploadedCloudVolume = true;
    }
    worker.flushGpuAssets(exec);
    resizeCanvas(canvas, getDpr());
    let donePromise = null;
    if (snap.commands && snap.commands.length > 0) {
      if (softwareRenderer && !sync && typeof exec.executePaced === "function") {
        drawInFlight = true;
        donePromise = exec.executePaced(snap.commands).finally(() => {
          drawInFlight = false;
        });
      } else {
        exec.execute(snap.commands);
      }
    }
    if (snap.readouts) {
      readouts.show(readoutTextFor(getScene(), snap.readouts, lastElapsedMs));
    }
    return donePromise ?? true;
  }

  return {
    present,
    measureDims: () => computeCanvasDims(canvas, getDpr()),
    setLastElapsedMs: (ms) => {
      lastElapsedMs = ms;
    },
    getLastElapsedMs: () => lastElapsedMs,
    isDrawInFlight: () => drawInFlight,
  };
}
