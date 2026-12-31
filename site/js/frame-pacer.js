// frame-pacer.js — one requestAnimationFrame loop, measured.
//
// Smoothness is a property of the *spacing* of frames, not their average:
// sixty frames a second with one 50 ms hitch looks worse than a steady
// fifty. So every frame's cost (the work we did) and interval (the time
// since the last frame) go into histograms, and the page reports the
// median, p95 and p99 rather than an average.
//
// Dynamic resolution is a safety net, not a quality setting: when a frame's
// cost runs close to the budget (a heavy moment: every light switching,
// books falling), the canvas is drawn with fewer pixels for a moment and
// recovers once it is calm. It changes pixels only: the simulation runs on
// its own fixed clock and never sees it.

import {
  BUCKET_MS,
  FrameHistogram,
  buildPacerStats,
  isValidDuration,
  markReadyAfterFirstFrame,
  publishPacerProbe,
  readGpuTimerMs,
  resolvePacerScale,
  summarizeHistogram,
} from "./frame-pacer-metrics.js";
import { GpuTimer } from "./gpu-timer.js";
import {
  NATIVE_SCALE,
  UPSCALER_BALANCED_SCALE,
  UPSCALER_MIN_SCALE,
  UPSCALER_QUALITY_SCALE,
  UPSCALER_ULTRA_QUALITY_SCALE,
  normalizeScaleLock,
  resolveViewportDimensions,
  stepRenderScale,
} from "./render-scale.js";

export {
  BUCKET_MS,
  FrameHistogram,
  GpuTimer,
  NATIVE_SCALE,
  UPSCALER_BALANCED_SCALE,
  UPSCALER_MIN_SCALE,
  UPSCALER_QUALITY_SCALE,
  UPSCALER_ULTRA_QUALITY_SCALE,
  isValidDuration,
  markReadyAfterFirstFrame,
  normalizeScaleLock,
  publishPacerProbe,
  readGpuTimerMs,
  resolveViewportDimensions,
  stepRenderScale,
  summarizeHistogram,
};

/**
 * Measures frames and steers the render scale.
 *
 * - `budgetMs`: the time a frame may take (default 1000/60).
 * - `minScale`: the fewest pixels per axis the safety net may drop to.
 * - A frame whose cost (or measured GPU time from `EXT_disjoint_timer_query`)
 *   passes 85 % of the budget shrinks the scale at once so the next frame's
 *   pixel work (∝ scale²) lands near 70 % of budget.
 * - So does an *interval* over 1.5 × the budget. The GPU runs after the
 *   JavaScript returns, so a GPU-bound frame shows up only as a late next
 *   frame, never as cost.
 * - After `calmFrames` calm frames (cost under 50 % of budget, on time),
 *   it grows back by `recover` per frame up to 1.
 * - A frame whose interval is over 1.5 × the display's refresh interval
 *   (the 10th-percentile interval, once there are 10) counts as dropped.
 */
export class FramePacer {
  constructor({
    budgetMs = 1000 / 60,
    minScale = UPSCALER_MIN_SCALE,
    maxScale = NATIVE_SCALE,
    calmFrames = 30,
    recover = 0.02,
    scaleLock = null,
    governor = null,
  } = {}) {
    this.budgetMs = budgetMs;
    this.minScale = minScale;
    this.maxScale = typeof maxScale === "number" && Number.isFinite(maxScale)
      ? Math.max(minScale, Math.min(NATIVE_SCALE, maxScale))
      : NATIVE_SCALE;
    this.calmFrames = calmFrames;
    this.recover = recover;
    this.scaleLock = null;
    this.scale = this.maxScale;
    this.calm = 0;
    this.dropped = 0;
    this.refreshMs = Infinity;
    this.gpuMs = null;
    this._governor = typeof governor === "function" ? governor : null;
    this.cost = new FrameHistogram();
    this.step = new FrameHistogram();
    this.encode = new FrameHistogram();
    this.gpu = new FrameHistogram();
    this.interval = new FrameHistogram();
    if (scaleLock !== null && scaleLock !== undefined) {
      this.setScaleLock(scaleLock);
    }
  }

  /**
   * Attaches (or clears with `null`) a Rust `Look::step_resolution` governor
   * callback `({ costMs, intervalMs, gpuMs }) => nextScale`. When attached,
   * `FramePacer` only measures timings and reports them to Rust; Rust owns
   * every render-scale decision.
   */
  setGovernor(governor) {
    this._governor = typeof governor === "function" ? governor : null;
  }

  /** Locks dynamic resolution to `[minScale, 1]` or clears the lock (`null`/`"auto"`). */
  setScaleLock(scale) {
    const locked = normalizeScaleLock(scale, this.minScale);
    this.scaleLock = locked;
    if (locked !== null) {
      this.scale = locked;
      this.calm = 0;
    }
    return this.scale;
  }

  /** Returns native output and scaled internal dimensions for `(clientWidth, clientHeight, dpr)`. */
  viewport(clientWidth, clientHeight, dpr = 1) {
    return resolveViewportDimensions(clientWidth, clientHeight, dpr, this.scale, this.minScale);
  }

  /**
   * Records one frame's timings and returns the next internal render scale
   * (output always stays native).
   */
  frame(costMs, intervalMs = null, gpuMs = null, stepMs = null, encodeMs = null) {
    this.cost.add(costMs);
    if (isValidDuration(stepMs)) this.step.add(stepMs);
    if (isValidDuration(encodeMs)) this.encode.add(encodeMs);
    const hasGpu = isValidDuration(gpuMs);
    if (hasGpu) {
      this.gpuMs = gpuMs;
      this.gpu.add(gpuMs);
    }
    let late = false;
    const validInterval = typeof intervalMs === "number" && Number.isFinite(intervalMs);
    if (validInterval) {
      this.interval.add(intervalMs);
      if (this.interval.count >= 10) this.refreshMs = this.interval.percentile(0.1);
      if (intervalMs > 1.5 * this.refreshMs) this.dropped += 1;
      late = intervalMs > 1.5 * this.budgetMs;
    }
    const next = resolvePacerScale({
      governor: this._governor,
      scale: this.scale,
      scaleLock: this.scaleLock,
      calm: this.calm,
      minScale: this.minScale,
      maxScale: this.maxScale,
      budgetMs: this.budgetMs,
      calmFrames: this.calmFrames,
      recover: this.recover,
      costMs,
      intervalMs: validInterval ? intervalMs : null,
      gpuMs: hasGpu ? gpuMs : null,
      late,
    });
    this.scale = next.scale;
    this.calm = next.calm;
    return this.scale;
  }

  /**
   * The numbers a page and browser-bench probe read: per-phase p50/p95/p99/max
   * (cost, step, encode, gpu, interval), refresh interval, dropped frames, scale,
   * scaleLock, upscaling flag, and gpuMs.
   */
  stats() {
    return buildPacerStats(this);
  }

  reset() {
    this.cost.reset();
    this.step.reset();
    this.encode.reset();
    this.gpu.reset();
    this.interval.reset();
    this.dropped = 0;
    this.calm = 0;
    this.refreshMs = Infinity;
    this.gpuMs = null;
  }
}

/** Frame-cost threshold (ms) above which `startFrameLoop` yields to the compositor. */
const SLOW_FRAME_MS = 50;

/**
 * The page's one animation loop. Each frame calls `onFrame(dtSeconds, scale)`
 * — dt is real time since the last frame (0 on the first), scale the
 * pacer's render scale — and measures the call. `onFrame` returns `false`
 * when it drew nothing (a still picture); such a frame is not recorded,
 * so idling neither fills the histogram nor moves the scale. Nothing else
 * should schedule work; the returned `{ stop }` ends the loop.
 * `raf`, `now`, `gpuTimer`, `onTiming`, and `yieldFrame` are injectable for
 * tests and Rust render-scale governors.
 */
export function startFrameLoop(
  onFrame,
  pacer,
  {
    raf = requestAnimationFrame,
    now = () => performance.now(),
    gpuTimer = null,
    onTiming = null,
    yieldFrame = null,
  } = {},
) {
  const scheduleSlow = yieldFrame ?? (
    typeof globalThis.requestAnimationFrame === "function"
    && raf === globalThis.requestAnimationFrame
      ? (fn) => raf(() => setTimeout(fn, 32))
      : raf
  );
  publishPacerProbe(pacer);
  let last = null;
  let drewLast = false;
  let running = true;
  function tick() {
    if (!running) return;
    if (gpuTimer && typeof gpuTimer.busy === "function" && gpuTimer.busy()) {
      raf(tick);
      return;
    }
    const start = now();
    const interval = last === null ? null : start - last;
    last = start;
    const timing = { stepMs: null, encodeMs: null };
    const drew = onFrame(interval === null ? 0 : interval / 1000, pacer.scale, timing) !== false;
    // An interval after an idle frame measures the idling, not the drawing.
    let costMs = 0;
    let intervalMs = null;
    if (drew) {
      costMs = now() - start;
      intervalMs = drewLast ? interval : null;
      const gpuMs = readGpuTimerMs(gpuTimer);
      pacer.frame(costMs, intervalMs, gpuMs, timing.stepMs, timing.encodeMs);
      if (onTiming) onTiming({ costMs, intervalMs, gpuMs, stepMs: timing.stepMs, encodeMs: timing.encodeMs, scale: pacer.scale });
    }
    drewLast = drew;
    if (drew && (costMs > SLOW_FRAME_MS || (intervalMs !== null && intervalMs > SLOW_FRAME_MS))) {
      scheduleSlow(tick);
    } else {
      raf(tick);
    }
  }
  raf(tick);
  return { stop: () => { running = false; } };
}
