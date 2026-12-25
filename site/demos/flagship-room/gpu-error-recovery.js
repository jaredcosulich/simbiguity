// gpu-error-recovery.js — WebGPU `uncapturederror` listener, error counter, and
// bounded automatic recovery-redraw tracker for the Flagship Period Room loop.

/** Default cap on consecutive error-triggered recovery redraws without intervening motion. */
export const MAX_CONSECUTIVE_ERROR_REDRAWS = 4;

/**
 * Attaches an `uncapturederror` listener to `device` (when present) and tracks
 * GPU validation errors plus bounded recovery redraw requests so a rejected
 * WebGPU submit never strands an idle demo on a black frame.
 */
export function createGpuErrorRecovery({
  device = null,
  onGpuError = null,
  maxErrorRedraws = MAX_CONSECUTIVE_ERROR_REDRAWS,
  onRequestRedraw = null,
} = {}) {
  let gpuErrors = 0;
  let redrawPending = false;
  let consecutiveErrorRedraws = 0;
  const errorRedrawCap = Math.max(1, Math.round(maxErrorRedraws) || MAX_CONSECUTIVE_ERROR_REDRAWS);

  function handleUncapturedError(ev) {
    gpuErrors += 1;
    onGpuError?.(gpuErrors, ev);
    if (consecutiveErrorRedraws < errorRedrawCap) {
      redrawPending = true;
      onRequestRedraw?.();
    }
  }

  if (typeof device?.addEventListener === "function") {
    device.addEventListener("uncapturederror", handleUncapturedError);
  }

  return {
    count() {
      return gpuErrors;
    },
    needsRedraw() {
      return redrawPending;
    },
    consumeRedraw() {
      if (!redrawPending) return false;
      redrawPending = false;
      consecutiveErrorRedraws += 1;
      return true;
    },
    noteActiveFrame() {
      redrawPending = false;
      consecutiveErrorRedraws = 0;
    },
    markDirty() {
      consecutiveErrorRedraws = 0;
      redrawPending = true;
      onRequestRedraw?.();
    },
    dispose() {
      if (typeof device?.removeEventListener === "function") {
        device.removeEventListener("uncapturederror", handleUncapturedError);
      }
    },
  };
}
