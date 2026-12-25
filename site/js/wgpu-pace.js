// wgpu-pace.js — keeps at most one WebGPU frame in flight for
// `WebGPUExecutor.executePaced` by awaiting the prior submission's
// `onSubmittedWorkDone` promise before submitting frame N.

/**
 * Creates a one-frame-in-flight submission pacer for a WebGPU device queue.
 *
 * Callers that want latest-moment input sampling await `whenSlotFree()`, sample
 * the camera/state and encode commands, then call `submit(words, onDone)` so
 * `onDone(now)` fires when this frame's GPU work finishes. `executePaced(words)`
 * composes `await whenSlotFree(); submit(words)` with the same `false`-on-
 * superseded contract so at most one GPU frame is ever in flight.
 */
export function createWgpuFramePacer(
  device,
  runFrame,
  { now = () => performance.now() } = {},
) {
  let paceToken = 0;
  let prevWorkDone = null;

  function invalidate() {
    paceToken += 1;
    prevWorkDone = null;
  }

  async function whenSlotFree() {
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
    return paceToken === token;
  }

  function submit(words, onDone = null) {
    const token = paceToken;
    runFrame(words);
    if (typeof device.queue.onSubmittedWorkDone === "function") {
      const rawDone = device.queue.onSubmittedWorkDone();
      if (rawDone && typeof rawDone.then === "function") {
        prevWorkDone = rawDone;
        if (typeof onDone === "function") {
          rawDone.then(
            () => {
              try {
                onDone(now());
              } catch {
                // Keep pacer slot release isolated from observer errors.
              }
            },
            () => {},
          );
        } else {
          rawDone.catch(() => {});
        }
      } else if (typeof onDone === "function") {
        onDone(now());
      }
    } else if (typeof onDone === "function") {
      onDone(now());
    }
    return paceToken === token;
  }

  async function executePaced(words, onDone = null) {
    const ready = await whenSlotFree();
    if (!ready) return false;
    return submit(words, onDone);
  }

  return { whenSlotFree, submit, executePaced, invalidate };
}
