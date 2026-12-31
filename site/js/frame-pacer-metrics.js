// frame-pacer-metrics.js — frame-time histograms, GPU timer reading, browser
// readiness/probe helpers, and scale-stepping helper extracted from `frame-pacer.js`.

import { stepRenderScale } from "./render-scale.js";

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
 * Resolves the next dynamic render scale and calm count for a `FramePacer`,
 * delegating to `governor` (Rust `Look::step_resolution`) when attached and
 * falling back to `stepRenderScale` otherwise.
 */
export function resolvePacerScale({
  governor,
  scale,
  scaleLock,
  calm,
  minScale,
  maxScale,
  budgetMs,
  calmFrames,
  recover,
  costMs,
  intervalMs,
  gpuMs,
  late,
}) {
  if (governor) {
    if (scaleLock !== null) {
      return { scale: scaleLock, calm: 0 };
    }
    const governed = governor({ costMs, intervalMs, gpuMs });
    return {
      scale: typeof governed === "number" && Number.isFinite(governed) ? governed : scale,
      calm,
    };
  }
  const paced = late ? Math.max(costMs, intervalMs) : costMs;
  const load = gpuMs !== null ? Math.max(costMs, gpuMs) : paced;
  return stepRenderScale({
    scale,
    scaleLock,
    calm,
    minScale,
    maxScale,
    budgetMs,
    calmFrames,
    recover,
    load,
  });
}

/** Builds the summary statistics snapshot returned by `FramePacer.stats()`. */
export function buildPacerStats(pacer) {
  const cost = summarizeHistogram(pacer.cost);
  const step = summarizeHistogram(pacer.step);
  const encode = summarizeHistogram(pacer.encode);
  const gpu = summarizeHistogram(pacer.gpu);
  const interval = summarizeHistogram(pacer.interval);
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
    refreshMs: Number.isFinite(pacer.refreshMs) ? pacer.refreshMs : 0,
    dropped: pacer.dropped,
    scale: pacer.scale,
    scaleLock: pacer.scaleLock,
    upscaling: pacer.scale < 0.999,
    gpuMs: pacer.gpuMs,
  };
}
