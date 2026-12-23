// gl-pace.js — non-blocking WebGL2 fence-sync pacing helpers used by
// `WebGL2Executor.executePaced` so heavy multi-pass frames do not stall the
// main thread on software WebGL2 backends (SwiftShader).

/** Offscreen render-target ids that warrant an intermediate `gl.flush()`. */
const PACE_FLUSH_TARGETS = new Set([0, 26, 35, 39]);

/** Draw count threshold before pacing into the main scene pass (target 0). */
export const PACE_SCENE_DRAW_THRESHOLD = 400;

/** Draw count threshold before pacing between shadow cube faces or cascade layers. */
export const PACE_SHADOW_DRAW_THRESHOLD = 1200;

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
 * Decides what pacing action (if any) `WebGL2Executor.executePaced` should take
 * before running command `cmd`, given `drawsSinceFlush` and whether an offscreen
 * framebuffer is currently bound (`hasBoundTarget`). Pure.
 * @param {{ op: string, id?: number | null }} cmd
 * @param {number} drawsSinceFlush
 * @param {boolean} hasBoundTarget
 * @returns {"fence-final" | "fence" | "flush" | "none"}
 */
export function paceCommandAction(cmd, drawsSinceFlush, hasBoundTarget) {
  if (drawsSinceFlush <= 0 || !hasBoundTarget || !cmd) return "none";
  if (cmd.op === "bindTarget") {
    if (cmd.id === null) return "fence-final";
    if (cmd.id === 0 && drawsSinceFlush >= PACE_SCENE_DRAW_THRESHOLD) return "fence";
    if (isPaceFlushTarget(cmd.id)) return "flush";
    return "none";
  }
  if (
    drawsSinceFlush >= PACE_SHADOW_DRAW_THRESHOLD
    && (cmd.op === "cubeFace" || cmd.op === "shadowLayer")
  ) {
    return "fence";
  }
  return "none";
}

/**
 * Allocation-free word-stream equivalent of {@link paceCommandAction}.
 * `arg0` is the first payload word (`words[p]`) for opcode `op`.
 */
export function paceWordAction(op, arg0, drawsSinceFlush, hasBoundTarget) {
  if (drawsSinceFlush <= 0 || !hasBoundTarget) return "none";
  if (op === 16) { // bindTarget
    if (arg0 === 0xffffffff) return "fence-final";
    if (arg0 === 0 && drawsSinceFlush >= PACE_SCENE_DRAW_THRESHOLD) return "fence";
    if (PACE_FLUSH_TARGETS.has(arg0)) return "flush";
    return "none";
  }
  if (drawsSinceFlush >= PACE_SHADOW_DRAW_THRESHOLD && (op === 19 || op === 37)) {
    return "fence";
  }
  return "none";
}

/**
 * Executes a non-`"none"` pacing action returned by {@link paceCommandAction}.
 * Returns `true` when the action awaited a GPU fence (caller must re-check its
 * superseding token) and `false` for a synchronous flush or no-op.
 * @param {WebGL2RenderingContext} gl
 * @param {"fence-final" | "fence" | "flush" | "none"} action
 * @returns {Promise<boolean>}
 */
export async function applyPaceAction(gl, action) {
  if (action === "fence-final") {
    await flushAndAwaitFence(gl, { timeoutMs: 8000 });
    return true;
  }
  if (action === "fence") {
    await flushAndAwaitFence(gl);
    return true;
  }
  if (action === "flush" && typeof gl.flush === "function") {
    gl.flush();
  }
  return false;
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

/**
 * Inserts a WebGL2 fence sync and polls `clientWaitSync` once per rAF until
 * the GPU finishes the preceding commands, then invokes `onDone(now())`.
 * Returns a cancellation function that stops polling and deletes the sync.
 */
export function glFenceDone(
  gl,
  onDone,
  {
    raf = (fn) =>
      typeof globalThis.requestAnimationFrame === "function"
        ? globalThis.requestAnimationFrame(fn)
        : setTimeout(() => fn(performance.now()), 0),
    now = () => performance.now(),
    maxFrames = 180,
  } = {},
) {
  if (typeof onDone !== "function") return () => {};
  if (!gl || typeof gl.fenceSync !== "function" || typeof gl.clientWaitSync !== "function") {
    if (gl && typeof gl.flush === "function") gl.flush();
    raf(() => onDone(now()));
    return () => {};
  }
  const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  if (!sync) {
    raf(() => onDone(now()));
    return () => {};
  }
  if (typeof gl.flush === "function") gl.flush();
  let cancelled = false;
  let polls = 0;

  function cleanup() {
    if (cancelled) return;
    cancelled = true;
    try {
      gl.deleteSync(sync);
    } catch {
      // Ignore deletion errors on lost contexts.
    }
  }

  function poll() {
    if (cancelled) return;
    polls += 1;
    if (typeof gl.isContextLost === "function" && gl.isContextLost()) {
      cleanup();
      return;
    }
    const status = gl.clientWaitSync(sync, 0, 0);
    if (
      status === gl.ALREADY_SIGNALED ||
      status === gl.CONDITION_SATISFIED ||
      status === gl.WAIT_FAILED ||
      polls >= maxFrames
    ) {
      cleanup();
      onDone(now());
      return;
    }
    raf(poll);
  }

  raf(poll);
  return cleanup;
}
