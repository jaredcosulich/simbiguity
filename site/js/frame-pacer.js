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

/** Bucket width of a FrameHistogram, milliseconds. */
export const BUCKET_MS = 0.25;

/**
 * Counts frame times in fixed 0.25 ms buckets (the last bucket holds
 * everything slower), so percentiles cost nothing to keep.
 */
export class FrameHistogram {
  constructor(maxMs = 100) {
    this.buckets = new Uint32Array(Math.ceil(maxMs / BUCKET_MS) + 1);
    this.count = 0;
  }

  /** Records one frame time, in milliseconds. */
  add(ms) {
    const k = Math.min(this.buckets.length - 1, Math.max(0, Math.floor(ms / BUCKET_MS)));
    this.buckets[k] += 1;
    this.count += 1;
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
  }
}

/**
 * Measures frames and steers the render scale.
 *
 * - `budgetMs`: the time a frame may take (default 1000/60).
 * - `minScale`: the fewest pixels per axis the safety net may drop to.
 * - A frame whose cost passes 85 % of the budget shrinks the scale at once
 *   so the next frame's pixel work (∝ scale²) lands near 70 % of budget.
 * - So does an *interval* over 1.5 × the budget. The GPU runs after the
 *   JavaScript returns, so a GPU-bound frame shows up only as a late next
 *   frame, never as cost.
 * - After `calmFrames` calm frames (cost under 50 % of budget, on time),
 *   it grows back by `recover` per frame up to 1.
 * - A frame whose interval is over 1.5 × the display's refresh interval
 *   (the 10th-percentile interval, once there are 10) counts as dropped.
 */
export class FramePacer {
  constructor({ budgetMs = 1000 / 60, minScale = 0.5, calmFrames = 30, recover = 0.02 } = {}) {
    this.budgetMs = budgetMs;
    this.minScale = minScale;
    this.calmFrames = calmFrames;
    this.recover = recover;
    this.scale = 1;
    this.calm = 0;
    this.dropped = 0;
    this.refreshMs = Infinity;
    this.cost = new FrameHistogram();
    this.interval = new FrameHistogram();
  }

  /**
   * Records one frame: `costMs` of work, `intervalMs` since the previous
   * frame (`null` for the first). Returns the render scale for the next frame.
   */
  frame(costMs, intervalMs = null) {
    this.cost.add(costMs);
    let late = false;
    if (intervalMs !== null) {
      this.interval.add(intervalMs);
      if (this.interval.count >= 10) this.refreshMs = this.interval.percentile(0.1);
      if (intervalMs > 1.5 * this.refreshMs) this.dropped += 1;
      late = intervalMs > 1.5 * this.budgetMs;
    }
    const load = late ? Math.max(costMs, intervalMs) : costMs;
    if (load > 0.85 * this.budgetMs) {
      // Pixel work scales with area: aim the next frame at 70 % of budget.
      const shrink = Math.sqrt((0.7 * this.budgetMs) / load);
      this.scale = Math.max(this.minScale, this.scale * shrink);
      this.calm = 0;
    } else if (costMs < 0.5 * this.budgetMs) {
      this.calm += 1;
      if (this.calm >= this.calmFrames) this.scale = Math.min(1, this.scale + this.recover);
    } else {
      this.calm = 0;
    }
    return this.scale;
  }

  /** The numbers a page shows: cost p50/p95/p99, refresh interval, dropped frames, scale. */
  stats() {
    return {
      frames: this.cost.count,
      p50: this.cost.percentile(0.5),
      p95: this.cost.percentile(0.95),
      p99: this.cost.percentile(0.99),
      refreshMs: Number.isFinite(this.refreshMs) ? this.refreshMs : 0,
      dropped: this.dropped,
      scale: this.scale,
    };
  }

  reset() {
    this.cost.reset();
    this.interval.reset();
    this.dropped = 0;
    this.calm = 0;
    this.refreshMs = Infinity;
  }
}

/**
 * The page's one animation loop. Each frame calls `onFrame(dtSeconds, scale)`
 * — dt is real time since the last frame (0 on the first), scale the
 * pacer's render scale — and measures the call. `onFrame` returns `false`
 * when it drew nothing (a still picture); such a frame is not recorded,
 * so idling neither fills the histogram nor moves the scale. Nothing else
 * should schedule work; the returned `{ stop }` ends the loop.
 * `raf` and `now` are injectable for tests.
 */
export function startFrameLoop(onFrame, pacer, { raf = requestAnimationFrame, now = () => performance.now() } = {}) {
  let last = null;
  let drewLast = false;
  let running = true;
  function tick() {
    if (!running) return;
    const start = now();
    const interval = last === null ? null : start - last;
    last = start;
    const drew = onFrame(interval === null ? 0 : interval / 1000, pacer.scale) !== false;
    // An interval after an idle frame measures the idling, not the drawing.
    if (drew) pacer.frame(now() - start, drewLast ? interval : null);
    drewLast = drew;
    raf(tick);
  }
  raf(tick);
  return { stop: () => { running = false; } };
}
