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
 * Non-blocking WebGL2 GPU frame timer via `EXT_disjoint_timer_query_webgl2`,
 * with a core-WebGL2 `fenceSync` fallback for frame-in-flight backpressure
 * and coarse GPU timing when the timer-query extension is unavailable.
 */
export class GpuTimer {
  constructor(gl, now = () => performance.now()) {
    this.gl = gl ?? null;
    this.now = now;
    this.ext = gl && typeof gl.getExtension === "function"
      ? gl.getExtension("EXT_disjoint_timer_query_webgl2")
      : null;
    this.supported = Boolean(
      this.ext
      && typeof gl.createQuery === "function"
      && typeof gl.beginQuery === "function"
      && typeof gl.endQuery === "function"
      && typeof gl.getQueryParameter === "function",
    );
    this.hasFence = Boolean(
      gl
      && typeof gl.fenceSync === "function"
      && typeof gl.getSyncParameter === "function"
      && typeof gl.deleteSync === "function",
    );
    this.pending = [];
    this.active = null;
    this.fence = null;
    this.fenceStart = 0;
    this.fenceMs = null;
    this.lastMs = null;
  }

  /** Starts timing a GPU frame if supported and not already active. */
  begin() {
    if (this.hasFence && !this.fence) this.fenceStart = this.now();
    if (!this.supported || this.active || this.pending.length >= 4) return;
    const q = this.gl.createQuery();
    if (!q) return;
    this.gl.beginQuery(this.ext.TIME_ELAPSED_EXT, q);
    this.active = q;
  }

  /** Ends timing the current GPU frame and queues it for asynchronous polling. */
  end() {
    if (this.active) {
      this.gl.endQuery(this.ext.TIME_ELAPSED_EXT);
      this.pending.push(this.active);
      this.active = null;
    }
    if (this.hasFence && !this.fence) {
      const sync = this.gl.fenceSync(this.gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
      if (sync) {
        this.fence = sync;
        if (typeof this.gl.flush === "function") this.gl.flush();
      }
    }
  }

  /**
   * Non-blocking check: returns `true` while the previously submitted GPU
   * frame has not yet signaled completion, preventing unbounded command-queue
   * backlogs on slow or software WebGL2 backends.
   */
  busy() {
    if (!this.fence) return false;
    const gl = this.gl;
    if (typeof gl.isContextLost === "function" && gl.isContextLost()) {
      this.fence = null;
      return false;
    }
    const status = gl.getSyncParameter(this.fence, gl.SYNC_STATUS);
    if (status === gl.UNSIGNALED) return true;
    gl.deleteSync(this.fence);
    this.fence = null;
    const elapsed = this.now() - this.fenceStart;
    if (!this.supported && Number.isFinite(elapsed) && elapsed >= 0) {
      this.fenceMs = elapsed;
      this.lastMs = elapsed;
    }
    return false;
  }

  /**
   * Polls completed GPU queries without blocking. Returns the latest completed
   * GPU frame duration in milliseconds, or `null` if none completed or the GPU
   * reported a disjoint event.
   */
  poll() {
    if (!this.supported) {
      this.busy();
      const ms = this.fenceMs;
      this.fenceMs = null;
      return ms;
    }
    if (this.pending.length === 0) return null;
    const gl = this.gl;
    const disjoint = gl.getParameter(this.ext.GPU_DISJOINT_EXT);
    let measured = null;
    while (this.pending.length > 0) {
      const q = this.pending[0];
      const available = gl.getQueryParameter(q, gl.QUERY_RESULT_AVAILABLE);
      if (!available) break;
      this.pending.shift();
      if (!disjoint) {
        const ns = gl.getQueryParameter(q, gl.QUERY_RESULT);
        if (typeof ns === "number" && Number.isFinite(ns) && ns >= 0) {
          measured = ns / 1e6;
          this.lastMs = measured;
        }
      }
      if (typeof gl.deleteQuery === "function") gl.deleteQuery(q);
    }
    return measured;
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
  constructor({ budgetMs = 1000 / 60, minScale = 0.5, calmFrames = 30, recover = 0.02 } = {}) {
    this.budgetMs = budgetMs;
    this.minScale = minScale;
    this.calmFrames = calmFrames;
    this.recover = recover;
    this.scale = 1;
    this.calm = 0;
    this.dropped = 0;
    this.refreshMs = Infinity;
    this.gpuMs = null;
    this.cost = new FrameHistogram();
    this.interval = new FrameHistogram();
  }

  /**
   * Records one frame: `costMs` of work, `intervalMs` since the previous
   * frame (`null` for the first), and optional `gpuMs` from a WebGL2 timer
   * query. Returns the render scale for the next frame.
   */
  frame(costMs, intervalMs = null, gpuMs = null) {
    this.cost.add(costMs);
    const hasGpu = typeof gpuMs === "number" && Number.isFinite(gpuMs) && gpuMs >= 0;
    if (hasGpu) this.gpuMs = gpuMs;
    let late = false;
    if (typeof intervalMs === "number" && Number.isFinite(intervalMs)) {
      this.interval.add(intervalMs);
      if (this.interval.count >= 10) this.refreshMs = this.interval.percentile(0.1);
      if (intervalMs > 1.5 * this.refreshMs) this.dropped += 1;
      late = intervalMs > 1.5 * this.budgetMs;
    }
    const paced = late ? Math.max(costMs, intervalMs) : costMs;
    const load = hasGpu ? Math.max(costMs, gpuMs) : paced;
    if (load > 0.85 * this.budgetMs) {
      // Pixel work scales with area: aim the next frame at 70 % of budget.
      const shrink = Math.sqrt((0.7 * this.budgetMs) / load);
      this.scale = Math.max(this.minScale, this.scale * shrink);
      this.calm = 0;
    } else if (load < 0.5 * this.budgetMs) {
      this.calm += 1;
      if (this.calm >= this.calmFrames) this.scale = Math.min(1, this.scale + this.recover);
    } else {
      this.calm = 0;
    }
    return this.scale;
  }

  /** The numbers a page shows: cost p50/p95/p99, refresh interval, dropped frames, scale, gpuMs. */
  stats() {
    return {
      frames: this.cost.count,
      p50: this.cost.percentile(0.5),
      p95: this.cost.percentile(0.95),
      p99: this.cost.percentile(0.99),
      refreshMs: Number.isFinite(this.refreshMs) ? this.refreshMs : 0,
      dropped: this.dropped,
      scale: this.scale,
      gpuMs: this.gpuMs,
    };
  }

  reset() {
    this.cost.reset();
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
    const drew = onFrame(interval === null ? 0 : interval / 1000, pacer.scale) !== false;
    // An interval after an idle frame measures the idling, not the drawing.
    let costMs = 0;
    let intervalMs = null;
    if (drew) {
      costMs = now() - start;
      intervalMs = drewLast ? interval : null;
      const gpuMs = gpuTimer ? gpuTimer.poll() : null;
      pacer.frame(costMs, intervalMs, gpuMs);
      if (onTiming) onTiming({ costMs, intervalMs, gpuMs, scale: pacer.scale });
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
