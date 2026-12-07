// orbit-input.js — drag to orbit, scroll to zoom, for any 3D view with
// `orbit(dYawDeg, dPitchDeg)` and `zoom(factor)`. Shared by the demos that
// have no click-to-pick (the circuit demos use circuit-3d/canvas-input.js).

/** Degrees of orbit per CSS pixel dragged. */
export const DEGREES_PER_PIXEL = 0.4;

/** Distance factor per wheel notch: out ×1.1, in ÷1.1. */
export const ZOOM_STEP = 1.1;

/**
 * The orbit for a drag of `dx, dy` CSS pixels: dragging right turns the
 * scene right (the camera left, so yaw falls), dragging down tilts it up.
 * Pure.
 * @returns {[number, number]} `[dYawDeg, dPitchDeg]`
 */
export function orbitDelta(dx, dy) {
  return [-dx * DEGREES_PER_PIXEL, dy * DEGREES_PER_PIXEL];
}

/** The zoom factor for a wheel turn: away from you moves out. Pure. */
export function zoomFactor(deltaY) {
  return deltaY > 0 ? ZOOM_STEP : 1 / ZOOM_STEP;
}

/**
 * Wires drag-to-orbit and wheel-to-zoom on `canvas`.
 * @param {HTMLCanvasElement} canvas
 * @param {() => { orbit: Function, zoom: Function }} getView the current view
 *   (a getter, because demos rebuild their view when the page state changes)
 * @param {() => void} onChange redraw after the camera moved
 */
export function bindOrbitZoom(canvas, getView, onChange) {
  let drag = null;
  canvas.addEventListener("pointerdown", (e) => {
    drag = { x: e.clientX, y: e.clientY };
    canvas.setPointerCapture(e.pointerId);
  });
  canvas.addEventListener("pointerup", () => { drag = null; });
  canvas.addEventListener("pointermove", (e) => {
    if (!drag) return;
    getView().orbit(...orbitDelta(e.clientX - drag.x, e.clientY - drag.y));
    drag = { x: e.clientX, y: e.clientY };
    onChange();
  });
  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    getView().zoom(zoomFactor(e.deltaY));
    onChange();
  }, { passive: false });
}
