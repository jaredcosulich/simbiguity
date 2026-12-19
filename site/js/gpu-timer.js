// gpu-timer.js — non-blocking WebGL2 GPU frame timer and fence backpressure.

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
