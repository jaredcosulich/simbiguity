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
  GpuTimer,
  NATIVE_SCALE,
  UPSCALER_BALANCED_SCALE,
  UPSCALER_MIN_SCALE,
  UPSCALER_QUALITY_SCALE,
  UPSCALER_ULTRA_QUALITY_SCALE,
  normalizeScaleLock,
  resolveViewportDimensions,
  stepRenderScale,
};

/** Bucket width of a FrameHistogram, milliseconds. */
export const BUCKET_MS = 0.25;

/** Returns `true` when `ms` is a finite, non-negative millisecond duration. */
export function isValidDuration(ms) {
  return typeof ms === "number" && Number.isFinite(ms) && ms >= 0;
}

/**
 * Safely reads the latest GPU frame time in milliseconds from `gpuTimer`,
 * tolerating executors whose timer omits `poll()` or `lastMs()`.
 */
export function readGpuTimerMs(gpuTimer) {
  if (!gpuTimer) return null;
  if (typeof gpuTimer.poll === "function") return gpuTimer.poll();
  if (typeof gpuTimer.lastMs === "function") return gpuTimer.lastMs();
  return null;
}

/**
 * Counts frame times in fixed 0.25 ms buckets (the last bucket holds
 * everything slower), so percentiles cost nothing to keep.
 */
export class FrameHistogram {
  constructor(maxMs = 100) {
    this.buckets = new Uint32Array(Math.ceil(maxMs / BUCKET_MS) + 1);
    this.count = 0;
    this.max = 0;
  }

  /** Records one frame time, in milliseconds. */
  add(ms) {
    const clamped = Math.max(0, ms);
    const k = Math.min(this.buckets.length - 1, Math.floor(clamped / BUCKET_MS));
    this.buckets[k] += 1;
    this.count += 1;
    if (clamped > this.max) this.max = clamped;
  }

  /**
   * The time `p` (0..1) of frames came in under, to the top of its bucket:
   * `percentile(0.99)` is the p99. `0` when nothing has been recorded.
   */
  percentile(p) {
    if (this.count === 0) return 0;
    const want = Math.max(1, Math.ceil(p * this.count));
    let seen = 0;
    for (let k = 0; k < this.buckets.length; k++) {
      seen += this.buckets[k];
      if (seen >= want) return (k + 1) * BUCKET_MS;
    }
    return this.buckets.length * BUCKET_MS;
  }

  reset() {
    this.buckets.fill(0);
    this.count = 0;
    this.max = 0;
  }
}

/** Summarises a `FrameHistogram` into `{ count, p50, p95, p99, max }`. */
export function summarizeHistogram(hist) {
  if (!hist || hist.count === 0) {
    return { count: 0, p50: 0, p95: 0, p99: 0, max: 0 };
  }
  return {
    count: hist.count,
    p50: hist.percentile(0.5),
    p95: hist.percentile(0.95),
    p99: hist.percentile(0.99),
    max: hist.max,
  };
}

/** Publishes the active `FramePacer` on the browser window for benchmark probes. */
export function publishPacerProbe(pacer, target = globalThis.window) {
  if (target && typeof target === "object") {
    target.__pacer = pacer;
  }
}

/**
 * Signals that a demo has painted its first real frame by setting
 * `document.body.dataset.ready = "true"` after the next animation frame.
 * Safe in headless or test environments where `document` or `requestAnimationFrame`
 * may be absent or injected.
 */
export function markReadyAfterFirstFrame({
  doc = globalThis.document,
  raf = globalThis.requestAnimationFrame,
} = {}) {
  const mark = () => {
    if (doc?.body?.dataset) {
      doc.body.dataset.ready = "true";
    }
  };
  mark.__simbiguityReadyMarker = true;
  if (typeof raf === "function") {
    raf(mark);
  } else {
    mark();
  }
}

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
    this.cost = new FrameHistogram();
    this.step = new FrameHistogram();
    this.encode = new FrameHistogram();
    this.gpu = new FrameHistogram();
    this.interval = new FrameHistogram();
    if (scaleLock !== null && scaleLock !== undefined) {
      this.setScaleLock(scaleLock);
    }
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
    if (typeof intervalMs === "number" && Number.isFinite(intervalMs)) {
      this.interval.add(intervalMs);
      if (this.interval.count >= 10) this.refreshMs = this.interval.percentile(0.1);
      if (intervalMs > 1.5 * this.refreshMs) this.dropped += 1;
      late = intervalMs > 1.5 * this.budgetMs;
    }
    const paced = late ? Math.max(costMs, intervalMs) : costMs;
    const load = hasGpu ? Math.max(costMs, gpuMs) : paced;
    const next = stepRenderScale({
      scale: this.scale,
      scaleLock: this.scaleLock,
      calm: this.calm,
      minScale: this.minScale,
      maxScale: this.maxScale,
      budgetMs: this.budgetMs,
      calmFrames: this.calmFrames,
      recover: this.recover,
      load,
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
    const cost = summarizeHistogram(this.cost);
    const step = summarizeHistogram(this.step);
    const encode = summarizeHistogram(this.encode);
    const gpu = summarizeHistogram(this.gpu);
    const interval = summarizeHistogram(this.interval);
    return {
      frames: cost.count,
      p50: cost.p50,
      p95: cost.p95,
      p99: cost.p99,
      max: cost.max,
      stepP50: step.p50,
      stepP95: step.p95,
      stepP99: step.p99,
      stepMax: step.max,
      encodeP50: encode.p50,
      encodeP95: encode.p95,
      encodeP99: encode.p99,
      encodeMax: encode.max,
      gpuP50: gpu.p50,
      gpuP95: gpu.p95,
      gpuP99: gpu.p99,
      gpuMax: gpu.max,
      intervalP50: interval.p50,
      intervalP95: interval.p95,
      intervalP99: interval.p99,
      intervalMax: interval.max,
      refreshMs: Number.isFinite(this.refreshMs) ? this.refreshMs : 0,
      dropped: this.dropped,
      scale: this.scale,
      scaleLock: this.scaleLock,
      upscaling: this.scale < 0.999,
      gpuMs: this.gpuMs,
    };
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
