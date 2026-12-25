// draw-queue.js — Canvas resizer and frame-paced async/sync draw queue for the
// Flagship Period Room demo, coalescing interactive redraws to one per rAF while
// serializing worker `frame()` calls across stepping hooks.

import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain, drawOrExplainPaced } from "../camera/unsupported.js";
import { effectiveDpr } from "./baked.js";
import { syncCausticsReadout, writeReadouts } from "./controls.js";

/** Creates a DPR-aware canvas backing-store resizer returning `[width, height]`. */
export function createCanvasResizer(
  canvas,
  exec,
  dprOption = () => globalThis.window?.devicePixelRatio ?? 1,
  dprCapOption = null,
) {
  const getDpr = typeof dprOption === "function"
    ? dprOption
    : (dprOption?.getDpr ?? dprOption?.getDevicePixelRatio ?? (() => globalThis.window?.devicePixelRatio ?? 1));
  const getDprCap = typeof dprCapOption === "function"
    ? dprCapOption
    : () => (typeof dprCapOption === "number" ? dprCapOption : null);
  return () => {
    const [w, h] = canvasSize(
      canvas.clientWidth,
      canvas.clientHeight,
      effectiveDpr(exec, getDpr(), getDprCap()),
    );
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  };
}

function createVsyncProbeScheduler(latencyTracker, rafFn, clock) {
  let pending = false;
  function schedule() {
    if (pending || !latencyTracker?.hasPendingVsync?.()) return;
    pending = true;
    rafFn((nextTs) => {
      pending = false;
      const ts = typeof nextTs === "number" && Number.isFinite(nextTs) ? nextTs : clock();
      latencyTracker.vsync(ts);
      if (latencyTracker.hasPendingVsync?.()) schedule();
    });
  }
  return schedule;
}

async function executeTrackedPacedDraw({
  exec,
  view,
  w,
  h,
  unsupported,
  drawPacedImpl,
  latencyTracker,
  scheduleVsyncProbe,
  onTextureNeeds,
}) {
  let token = null;
  const onDone = latencyTracker
    ? (tDone) => {
        latencyTracker.gpuDone(token, tDone);
        scheduleVsyncProbe();
      }
    : null;
  if (typeof exec?.whenSlotFree === "function" && typeof exec?.submitPaced === "function") {
    await drawPacedImpl(exec, null, unsupported, {
      sample: async () => {
        token = latencyTracker?.consume() ?? null;
        const words = await view.frame(w, h);
        onTextureNeeds?.(view.textureNeeds?.());
        return words;
      },
      onDone,
    });
    return;
  }
  token = latencyTracker?.consume() ?? null;
  const words = await view.frame(w, h);
  onTextureNeeds?.(view.textureNeeds?.());
  if (onDone) await drawPacedImpl(exec, words, unsupported, { onDone });
  else await drawPacedImpl(exec, words, unsupported);
}

function finishDrawReadouts(doc, exec, view, onFrameMs, onSyncQuality, writeReadoutsImpl, ms) {
  onFrameMs(ms);
  const readouts = onSyncQuality?.() ?? view.readouts();
  writeReadoutsImpl(doc, readouts, ms);
  syncCausticsReadout(doc, exec, view, readouts);
}

/**
 * Wraps `createFrameScheduler` for the Flagship Room demo so interactive redraws
 * coalesce to at most one paced frame per animation frame while keeping `drawSync`
 * available for deterministic deep-link captures and worker-backed stepping hooks.
 */
export function createDrawQueue(
  canvas,
  exec,
  unsupported,
  getView,
  onFrameMs,
  onBeforeDraw = null,
  {
    doc = globalThis.document,
    drawImpl = drawOrExplain,
    drawPacedImpl = drawOrExplainPaced,
    writeReadoutsImpl = writeReadouts,
    now,
    nowMs,
    getDevicePixelRatio,
    getDpr,
    getDprCap = null,
    raf,
    cancelRaf,
    onSyncQuality = null,
    latencyTracker = null,
    onTextureNeeds = null,
  } = {},
) {
  const clock = now ?? nowMs ?? (() => performance.now());
  const dprGetter = getDevicePixelRatio ?? getDpr ?? (() => globalThis.window?.devicePixelRatio ?? 1);
  const resizeCanvas = createCanvasResizer(canvas, exec, dprGetter, getDprCap);
  let inFlight = null;

  const rafFn =
    raf ??
    (typeof globalThis.requestAnimationFrame === "function"
      ? (fn) => globalThis.requestAnimationFrame(fn)
      : (fn) => setTimeout(() => fn(clock()), 0));
  const cancelRafFn =
    cancelRaf ??
    (typeof globalThis.cancelAnimationFrame === "function"
      ? (id) => globalThis.cancelAnimationFrame(id)
      : (id) => clearTimeout(id));

  const scheduleVsyncProbe = createVsyncProbeScheduler(latencyTracker, rafFn, clock);

  async function renderFrame(ts) {
    if (typeof ts === "number" && Number.isFinite(ts)) {
      latencyTracker?.vsync(ts);
    }
    const run = (async () => {
      const [w, h] = resizeCanvas();
      onSyncQuality?.();
      const t0 = clock();
      if (onBeforeDraw) await onBeforeDraw();
      const view = getView();
      await executeTrackedPacedDraw({
        exec,
        view,
        w,
        h,
        unsupported,
        drawPacedImpl,
        latencyTracker,
        scheduleVsyncProbe,
        onTextureNeeds,
      });
      if (exec.consumeSegmentMiss?.()) {
        await view.invalidateSegments?.();
        const retryWords = await view.frame(w, h);
        await drawPacedImpl(exec, retryWords, unsupported);
      }
      finishDrawReadouts(doc, exec, view, onFrameMs, onSyncQuality, writeReadoutsImpl, clock() - t0);
    })();
    const settled = run.catch(() => {});
    inFlight = settled;
    try {
      await run;
    } finally {
      if (inFlight === settled) inFlight = null;
    }
  }

  const scheduler = createFrameScheduler({ draw: renderFrame, raf: rafFn, cancelRaf: cancelRafFn });

  function drawSync() {
    const view = getView();
    if (view?.isWorker) {
      scheduler.cancel();
      const prev = inFlight;
      const run = (async () => {
        if (prev) await prev;
        const [w, h] = resizeCanvas();
        onSyncQuality?.();
        const t0 = clock();
        const words = await view.frame(w, h);
        onTextureNeeds?.(view.textureNeeds?.());
        drawImpl(exec, words, unsupported);
        if (exec.consumeSegmentMiss?.()) {
          await view.invalidateSegments?.();
          drawImpl(exec, await view.frame(w, h), unsupported);
        }
        finishDrawReadouts(doc, exec, view, onFrameMs, onSyncQuality, writeReadoutsImpl, clock() - t0);
      })();
      const settled = run.catch(() => {});
      inFlight = settled;
      return run.finally(() => {
        if (inFlight === settled) inFlight = null;
      });
    }
    const [w, h] = resizeCanvas();
    onSyncQuality?.();
    const t0 = clock();
    const words = view.frame(w, h);
    onTextureNeeds?.(view.textureNeeds?.());
    drawImpl(exec, words, unsupported);
    if (exec.consumeSegmentMiss?.()) {
      view.invalidateSegments?.();
      drawImpl(exec, view.frame(w, h), unsupported);
    }
    finishDrawReadouts(doc, exec, view, onFrameMs, onSyncQuality, writeReadoutsImpl, clock() - t0);
    return undefined;
  }

  return {
    resizeCanvas,
    draw: async () => {
      if (inFlight) await inFlight;
      return scheduler.drawNow();
    },
    drawSettlingFrame: async () => {
      if (inFlight) {
        await inFlight;
        return;
      }
      if (scheduler.isDrawing()) return;
      return scheduler.drawNow();
    },
    requestRedraw: (beforeDraw) => scheduler.requestRedraw(beforeDraw),
    scheduleDraw: (beforeDraw) => scheduler.requestRedraw(beforeDraw),
    drawSync,
  };
}
