// unsupported.js — the camera demo's "this browser cannot draw HDR frames"
// overlay. HDR frames need float render targets; without them there is no
// degraded path, so the page explains why instead of drawing nothing.

import { HdrUnsupportedError } from "../../js/webgl2-executor.js";

/**
 * What the overlay should say for error `e` thrown while drawing: the
 * explanation for a missing float-target extension, `null` for no error.
 * Any other error is a bug, so it is rethrown rather than shown. Pure.
 * @param {unknown} e
 * @returns {string | null}
 */
export function unsupportedMessage(e) {
  if (e == null) return null;
  if (e instanceof HdrUnsupportedError) return e.message;
  throw e;
}

/**
 * Replays `commands` on `exec`; on a browser without float targets shows
 * `overlay` (its `<p>` holding the reason) instead. Returns whether the
 * frame was drawn.
 */
export function drawOrExplain(exec, commands, overlay) {
  let message = null;
  try {
    exec.execute(commands);
  } catch (e) {
    message = unsupportedMessage(e);
  }
  overlay.hidden = message === null;
  if (message !== null) overlay.querySelector("p").textContent = message;
  return message === null;
}

/**
 * Asynchronous counterpart to `drawOrExplain` that yields between offscreen
 * render passes via `exec.executePaced` (or `whenSlotFree` + `submitPaced`
 * when a `sample` callback is provided so latest-moment state is encoded after
 * the previous GPU frame finishes).
 */
export async function drawOrExplainPaced(exec, commands, overlay, options = null) {
  const sample = typeof options === "function" ? options : (options?.sample ?? null);
  const onDone = typeof options === "object" && options !== null ? (options.onDone ?? null) : null;
  let message = null;
  try {
    if (typeof sample === "function") {
      if (typeof exec.whenSlotFree === "function" && typeof exec.submitPaced === "function") {
        const ready = await exec.whenSlotFree();
        if (!ready) return false;
        const words = await sample();
        if (words == null) return false;
        exec.submitPaced(words, onDone);
      } else {
        const words = await sample();
        if (words == null) return false;
        await exec.executePaced(words);
        if (typeof onDone === "function") onDone(performance.now());
      }
    } else if (
      typeof onDone === "function" &&
      typeof exec.whenSlotFree === "function" &&
      typeof exec.submitPaced === "function"
    ) {
      const ready = await exec.whenSlotFree();
      if (!ready) return false;
      exec.submitPaced(commands, onDone);
    } else {
      await exec.executePaced(commands);
      if (typeof onDone === "function") onDone(performance.now());
    }
  } catch (e) {
    message = unsupportedMessage(e);
  }
  overlay.hidden = message === null;
  if (message !== null) overlay.querySelector("p").textContent = message;
  return message === null;
}
