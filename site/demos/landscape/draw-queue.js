// draw-queue.js — Serialized frame-draw queue preventing overlapping
// `executePaced` frames from superseding each other and resolving early.

/**
 * Wraps an async single-frame `renderOnce` callback so at most one frame runs
 * at a time. Overlapping calls coalesce into one follow-up pass:
 *
 * - `draw()` waits until any active pass AND its own coalesced pass complete,
 *   guaranteeing a painted canvas before startup `ready` is signalled.
 * - `schedule()` triggers a background redraw without ever interrupting an
 *   in-flight frame.
 */
export function createSerializedDrawer(renderOnce) {
  let active = null;
  let dirty = false;
  let waiters = [];

  const runLoop = async () => {
    let firstError = null;
    try {
      do {
        dirty = false;
        const batch = waiters;
        waiters = [];
        try {
          await renderOnce();
          for (const w of batch) w.resolve();
        } catch (err) {
          firstError = firstError ?? err;
          for (const w of batch) w.reject(err);
        }
      } while (dirty);
    } finally {
      active = null;
    }
    if (firstError) throw firstError;
  };

  function draw() {
    dirty = true;
    const done = new Promise((resolve, reject) => {
      waiters.push({ resolve, reject });
    });
    if (!active) {
      active = runLoop().catch(() => {});
    }
    return done;
  }

  function schedule() {
    dirty = true;
    if (!active) {
      active = runLoop().catch(() => {});
    }
  }

  return { draw, schedule };
}
