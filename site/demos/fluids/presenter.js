// presenter.js — Worker and main-thread frame presentation for the fluids demo
// (2D pixel canvas blitting, 3D WebGL2 volume upload, paced software execution,
// and readout updates).

import { canvasSize } from "../circuit-3d/pointer.js";
import { readoutTextFor } from "./format.js";
import { POOL_VIEWS, isPixelView } from "./state.js";

/** Blits a raw RGBA pixel buffer from the worker onto `canvas`. */
export function blitRgba(canvas, bytes, width, height) {
  if (!bytes || width <= 0 || height <= 0) return;
  if (canvas.width !== width) canvas.width = width;
  if (canvas.height !== height) canvas.height = height;
  const clamped = new Uint8ClampedArray(bytes.buffer, bytes.byteOffset, width * height * 4);
  canvas.getContext("2d").putImageData(new ImageData(clamped, width, height), 0, 0);
}

/**
 * Creates a fluids presenter that renders 2D pixel views and 3D WebGL2 room
 * views from either worker snapshots or a main-thread `Fluids` session.
 */
export function createFluidsPresenter({
  viewCanvas,
  compareCanvas = null,
  tankCanvas,
  exec,
  worker,
  readouts,
  softwareRenderer = false,
  threadInfo = null,
  getView,
  getSlice2d = () => false,
  getTankOpts = () => ({ preset: "stir", re: 100 }),
  getDye0,
  getDpr = () => (typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1),
}) {
  let drawInFlight = false;
  let lastStepMs = null;
  let lastIterations = 0;
  let lastReadouts = null;
  let activeThreadInfo = threadInfo ? { ...threadInfo } : null;

  const measureViewDims = () =>
    canvasSize(viewCanvas.clientWidth || 640, viewCanvas.clientHeight || 480, getDpr());

  const applyViewSize = () => {
    const [w, h] = measureViewDims();
    if (viewCanvas.width !== w || viewCanvas.height !== h) {
      viewCanvas.width = w;
      viewCanvas.height = h;
    }
    return [w, h];
  };

  const updateReadoutsFrom = (r, iterations, stepMs) => {
    if (!r) return;
    const view = getView();
    const pool = POOL_VIEWS.includes(view);
    const perf = activeThreadInfo
      ? { iterations, stepMs, ...activeThreadInfo }
      : { iterations, stepMs };
    readouts.show(readoutTextFor(view, r, pool, getDye0(), perf));
  };

  const mirrorCompareFallback = () => {
    if (!compareCanvas || compareCanvas.closest?.("[hidden]")) return;
    const w = viewCanvas.width;
    const h = viewCanvas.height;
    if (w <= 0 || h <= 0) return;
    if (compareCanvas.width !== w || compareCanvas.height !== h) {
      compareCanvas.width = w;
      compareCanvas.height = h;
    }
    const ctx2d = compareCanvas.getContext?.("2d");
    if (ctx2d) ctx2d.drawImage(viewCanvas, 0, 0, w, h);
  };

  function presentWorkerSnapshot(snap, { sync = false } = {}) {
    if (!snap || snap.empty) return null;
    if (snap.stepMs > 0) lastStepMs = snap.stepMs;
    if (Number.isFinite(snap.iterations)) lastIterations = snap.iterations;
    if (activeThreadInfo && Number.isFinite(snap.threads) && snap.threads >= 1) {
      activeThreadInfo = { ...activeThreadInfo, threads: snap.threads };
    }
    if (snap.readouts) lastReadouts = snap.readouts;

    let donePromise = null;
    if (isPixelView(getView(), getSlice2d())) {
      const img = snap.buffers?.image;
      if (img && snap.imageWidth > 0 && snap.imageHeight > 0) {
        blitRgba(tankCanvas, img, snap.imageWidth, snap.imageHeight);
      }
    } else {
      if (softwareRenderer && drawInFlight && !sync) return null;
      worker.flushGpuAssets(exec);
      applyViewSize();
      const vol = snap.buffers?.volume;
      if (vol && Array.isArray(snap.volumeDims) && snap.volumeDims.length === 3) {
        const [nx, ny, nz] = snap.volumeDims;
        exec.uploadVolume(0, nx, ny, nz, vol);
      }
      if (snap.commands && snap.commands.length > 0) {
        if (softwareRenderer && !sync && typeof exec.executePaced === "function") {
          drawInFlight = true;
          donePromise = exec.executePaced(snap.commands).finally(() => {
            drawInFlight = false;
            mirrorCompareFallback();
          });
        } else {
          exec.execute(snap.commands);
          mirrorCompareFallback();
        }
      }
    }
    updateReadoutsFrom(lastReadouts, lastIterations, lastStepMs);
    return donePromise ?? true;
  }

  function drawMain(sim) {
    if (!sim) return;
    if (isPixelView(getView(), getSlice2d())) {
      sim.draw(tankCanvas);
    } else {
      const [w, h] = applyViewSize();
      if (typeof sim.volumeDims === "function" && typeof sim.volume === "function") {
        const [nx, ny, nz] = sim.volumeDims();
        exec.uploadVolume(0, nx, ny, nz, sim.volume());
      }
      exec.execute(sim.frame(w, h));
      mirrorCompareFallback();
    }
    const rawReadouts = sim.readouts();
    const tankOpts = getTankOpts();
    const outReadouts = getView() === "tank" && tankOpts?.preset === "cylinder" && typeof sim.strouhal === "function"
      ? {
          ...rawReadouts,
          strouhal: sim.strouhal(),
          williamsonStrouhal: sim.williamsonStrouhal(),
          reynolds: tankOpts.re,
        }
      : rawReadouts;
    updateReadoutsFrom(outReadouts, sim.lastIterations(), lastStepMs);
  }

  return {
    measureViewDims,
    applyViewSize,
    updateReadoutsFrom,
    presentWorkerSnapshot,
    drawMain,
    resetMetrics: () => {
      lastStepMs = null;
      lastReadouts = null;
    },
    setLastStepMs: (ms) => {
      lastStepMs = ms;
    },
    getLastStepMs: () => lastStepMs,
    isDrawInFlight: () => drawInFlight,
  };
}
