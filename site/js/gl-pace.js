// gl-pace.js — non-blocking WebGL2 fence-sync pacing helpers used by
// `WebGL2Executor.executePaced` so heavy multi-pass frames do not stall the
// main thread on software WebGL2 backends (SwiftShader).

/** Offscreen render-target ids that warrant an intermediate `gl.flush()`. */
const PACE_FLUSH_TARGETS = new Set([0, 26, 35, 39]);

/**
 * Returns whether switching to offscreen target `targetId` should flush prior
 * GPU work so software rasterisers stay responsive. Pure.
 * @param {number | null} targetId
 * @returns {boolean}
 */
export function isPaceFlushTarget(targetId) {
  return targetId !== null && PACE_FLUSH_TARGETS.has(targetId);
}

/**
 * Inserts a WebGL2 GPU fence, flushes queued commands, and polls
 * `clientWaitSync` without blocking the main thread until the fence signals,
 * context is lost, or `timeoutMs` elapses.
 * @param {WebGL2RenderingContext} gl
 * @param {{ timeoutMs?: number, pollMs?: number }} [options]
 * @returns {Promise<"signaled" | "timeout" | "lost" | "fallback">}
 */
export async function flushAndAwaitFence(gl, { timeoutMs = 4200, pollMs = 25 } = {}) {
  if (typeof gl.fenceSync !== "function" || typeof gl.clientWaitSync !== "function") {
    if (typeof gl.flush === "function") gl.flush();
    await new Promise((r) => setTimeout(r, 0));
    return "fallback";
  }
  const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  if (!sync) return "fallback";
  if (typeof gl.flush === "function") gl.flush();
  try {
    const deadline = performance.now() + timeoutMs;
    while (performance.now() < deadline) {
      if (typeof gl.isContextLost === "function" && gl.isContextLost()) return "lost";
      const status = gl.clientWaitSync(sync, gl.SYNC_FLUSH_COMMANDS_BIT, 0);
      if (
        status === gl.ALREADY_SIGNALED
        || status === gl.CONDITION_SATISFIED
        || status === gl.WAIT_FAILED
      ) {
        return "signaled";
      }
      await new Promise((r) => setTimeout(r, pollMs));
    }
    return "timeout";
  } finally {
    gl.deleteSync(sync);
  }
}
