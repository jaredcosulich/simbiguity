// wgpu-pace.js — keeps at most one WebGPU frame in flight for
// `WebGPUExecutor.executePaced` by awaiting the prior submission's
// `onSubmittedWorkDone` promise before submitting frame N.

/**
 * Creates a one-frame-in-flight submission pacer for a WebGPU device queue.
 *
 * `executePaced(words)` awaits the previous frame's `onSubmittedWorkDone()`
 * promise before calling `runFrame(words)`, then stores the new submission's
 * completion promise so CPU preparation of frame N+1 overlaps GPU execution of
 * frame N without ever exceeding one in-flight frame. If a newer `executePaced`
 * or `invalidate()` arrives while awaiting, the superseded call returns `false`
 * without submitting.
 */
export function createWgpuFramePacer(device, runFrame) {
  let paceToken = 0;
  let prevWorkDone = null;

  function invalidate() {
    paceToken += 1;
    prevWorkDone = null;
  }

  async function executePaced(words) {
    const token = ++paceToken;
    while (prevWorkDone) {
      const pending = prevWorkDone;
      try {
        await pending;
      } finally {
        if (prevWorkDone === pending) prevWorkDone = null;
      }
      if (paceToken !== token) return false;
    }
    runFrame(words);
    if (typeof device.queue.onSubmittedWorkDone === "function") {
      const done = device.queue.onSubmittedWorkDone();
      if (done && typeof done.catch === "function") done.catch(() => {});
      prevWorkDone = done;
    }
    return paceToken === token;
  }

  return { executePaced, invalidate };
}
