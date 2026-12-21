// frame-scheduler.js — coalesces high-frequency input and resize redraws
// into at most one draw per animation frame, with optional once-per-frame
// pre-draw hooks (such as RT GI scene refits).

function isThenable(value) {
  return value !== null && (typeof value === "object" || typeof value === "function")
    && typeof value.then === "function";
}

function defaultRaf(fn) {
  return requestAnimationFrame(fn);
}

function defaultCancelRaf(id) {
  if (typeof cancelAnimationFrame === "function") {
    cancelAnimationFrame(id);
  }
}

/**
 * Creates a frame-paced redraw scheduler around `draw`.
 *
 * Multiple `requestRedraw(beforeDraw?)` calls between animation frames set a
 * single dirty flag and schedule at most one `raf` callback. Any `beforeDraw`
 * hook passed to `requestRedraw` is deduplicated by function identity and runs
 * at most once right before that frame's `draw`.
 *
 * Async `draw` / `beforeDraw` hooks never overlap: redraws requested while a
 * frame is in flight coalesce into a single `raf` tick after it settles.
 */
export function createFrameScheduler({
  draw,
  raf = defaultRaf,
  cancelRaf = defaultCancelRaf,
}) {
  let dirty = false;
  let scheduled = false;
  let drawing = false;
  let rafId = null;
  let activePromise = null;
  const pendingBeforeDraw = new Set();

  function cancelPendingRaf() {
    if (!scheduled) return;
    scheduled = false;
    const id = rafId;
    rafId = null;
    if (id !== null && id !== undefined) {
      cancelRaf(id);
    }
  }

  function scheduleIfDirty() {
    if (dirty && !scheduled && !drawing) {
      scheduled = true;
      rafId = raf(flush);
    }
  }

  function finish() {
    drawing = false;
    activePromise = null;
    scheduleIfDirty();
  }

  function takeBeforeDraw() {
    if (pendingBeforeDraw.size === 0) return [];
    const hooks = Array.from(pendingBeforeDraw);
    pendingBeforeDraw.clear();
    return hooks;
  }

  function runRemainingAsync(firstPromise, hooks, startIndex, ts) {
    return (async () => {
      await firstPromise;
      for (let i = startIndex; i < hooks.length; i += 1) {
        await hooks[i](ts);
      }
      return draw(ts);
    })();
  }

  function startRun(hooks, ts, catchUnhandled) {
    drawing = true;
    let result;
    try {
      for (let i = 0; i < hooks.length; i += 1) {
        const hookResult = hooks[i](ts);
        if (isThenable(hookResult)) {
          result = runRemainingAsync(hookResult, hooks, i + 1, ts);
          break;
        }
      }
      if (result === undefined) {
        result = draw(ts);
      }
    } catch (err) {
      finish();
      throw err;
    }
    if (isThenable(result)) {
      const done = result.finally(finish);
      activePromise = done.catch(() => {});
      return catchUnhandled ? activePromise : done;
    }
    finish();
    return result;
  }

  function flush(ts) {
    scheduled = false;
    rafId = null;
    if (!dirty || drawing) return;
    dirty = false;
    const hooks = takeBeforeDraw();
    startRun(hooks, ts, true);
  }

  function requestRedraw(beforeDraw = null) {
    if (typeof beforeDraw === "function") {
      pendingBeforeDraw.add(beforeDraw);
    }
    dirty = true;
    scheduleIfDirty();
  }

  async function drawNow() {
    while (activePromise) {
      await activePromise;
    }
    cancelPendingRaf();
    dirty = false;
    const hooks = takeBeforeDraw();
    return startRun(hooks, null, false);
  }

  function cancel() {
    dirty = false;
    pendingBeforeDraw.clear();
    cancelPendingRaf();
  }

  return {
    requestRedraw,
    drawNow,
    cancel,
    isPending: () => dirty || scheduled,
    isDrawing: () => drawing,
  };
}
