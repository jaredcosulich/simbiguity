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
 * render passes via `exec.executePaced` so software WebGL2 backends do not
 * block the main thread during heavy multi-pass frames.
 */
export async function drawOrExplainPaced(exec, commands, overlay) {
  let message = null;
  try {
    await exec.executePaced(commands);
  } catch (e) {
    message = unsupportedMessage(e);
  }
  overlay.hidden = message === null;
  if (message !== null) overlay.querySelector("p").textContent = message;
  return message === null;
}
