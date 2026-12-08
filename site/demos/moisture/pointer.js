// pointer.js — canvas click-to-drip, drag-to-orbit and wheel-zoom helpers.

/** Distance threshold in CSS pixels that distinguishes a drag from a click. */
export const DRAG_THRESHOLD_PX = 4;

/** Radians of orbit per CSS pixel dragged. */
export const ORBIT_SENSITIVITY = 0.008;

/** Returns true when pointer displacement `(dx, dy)` exceeds the click threshold. Pure. */
export function isDragMotion(dx, dy) {
  return Math.hypot(dx, dy) > DRAG_THRESHOLD_PX;
}

/**
 * Converts client coordinates into backing-store pixel coordinates on `rect`. Pure.
 * @param {number} clientX
 * @param {number} clientY
 * @param {{ left: number, top: number }} rect
 * @param {number} dpr
 */
export function canvasPixelCoords(clientX, clientY, rect, dpr) {
  const scale = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  return [(clientX - rect.left) * scale, (clientY - rect.top) * scale];
}

/** Zoom multiplier for one wheel step (`> 1` zooms out, `< 1` zooms in). Pure. */
export function wheelZoomFactor(deltaY) {
  return deltaY > 0 ? 1.08 : 0.92;
}

/**
 * Binds pointer drag-to-orbit, short click-to-drip, and wheel-to-zoom on `canvas`.
 * @param {HTMLCanvasElement} canvas
 * @param {{
 *   onOrbit: (dYaw: number, dPitch: number) => void,
 *   onDripAt: (px: number, py: number) => void,
 *   onZoom: (factor: number) => void,
 * }} handlers
 * @param {() => number} [getDpr]
 */
export function bindCanvasPointer(canvas, handlers, getDpr = () => window.devicePixelRatio || 1) {
  let dragStart = null;
  let dragged = false;

  canvas.addEventListener("pointerdown", (e) => {
    canvas.setPointerCapture?.(e.pointerId);
    dragStart = { x: e.clientX, y: e.clientY };
    dragged = false;
  });

  canvas.addEventListener("pointermove", (e) => {
    if (!dragStart) return;
    const dx = e.clientX - dragStart.x;
    const dy = e.clientY - dragStart.y;
    if (!dragged && isDragMotion(dx, dy)) dragged = true;
    if (dragged) {
      handlers.onOrbit(-dx * ORBIT_SENSITIVITY, dy * ORBIT_SENSITIVITY);
      dragStart = { x: e.clientX, y: e.clientY };
    }
  });

  canvas.addEventListener("pointerup", (e) => {
    if (dragStart && !dragged) {
      const [px, py] = canvasPixelCoords(
        e.clientX,
        e.clientY,
        canvas.getBoundingClientRect(),
        getDpr(),
      );
      handlers.onDripAt(px, py);
    }
    dragStart = null;
    dragged = false;
  });

  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    handlers.onZoom(wheelZoomFactor(e.deltaY));
  }, { passive: false });
}
