// pointer.js — canvas orbit, click/drag predator steering and wheel-zoom helpers.

/** Manhattan displacement threshold in CSS pixels separating clicks from drags. */
export const DRAG_THRESHOLD_PX = 3;

/** Radians of orbit per CSS pixel dragged. */
export const ORBIT_SENSITIVITY = 0.007;

/** Returns true when pointer displacement `(dx, dy)` exceeds the click threshold. Pure. */
export function isDragMotion(dx, dy) {
  return Math.abs(dx) + Math.abs(dy) > DRAG_THRESHOLD_PX;
}

/** Converts client coordinates into backing-store pixel coordinates on `rect`. Pure. */
export function canvasPixelCoords(clientX, clientY, rect, dpr) {
  const scale = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  return [(clientX - rect.left) * scale, (clientY - rect.top) * scale];
}

/** Zoom multiplier for one wheel step (`> 1` zooms out, `< 1` zooms in). Pure. */
export function wheelZoomFactor(deltaY) {
  return deltaY > 0 ? 1.1 : 0.91;
}

/**
 * Binds drag-to-orbit, click-or-steer-drag predator aiming and wheel-zoom on `canvas`.
 * @param {HTMLCanvasElement} canvas
 * @param {{
 *   isSteerMode: () => boolean,
 *   onOrbit: (dYaw: number, dPitch: number) => void,
 *   onSteerAt: (px: number, py: number) => void,
 *   onZoom: (factor: number) => void,
 * }} handlers
 * @param {() => number} [getDpr]
 */
export function bindCanvasPointer(canvas, handlers, getDpr = () => window.devicePixelRatio || 1) {
  let dragging = false;
  let moved = false;
  let lastX = 0;
  let lastY = 0;

  const steerAtEvent = (e) => {
    const [px, py] = canvasPixelCoords(
      e.clientX,
      e.clientY,
      canvas.getBoundingClientRect(),
      getDpr(),
    );
    handlers.onSteerAt(px, py);
  };

  canvas.addEventListener("pointerdown", (e) => {
    dragging = true;
    moved = false;
    lastX = e.clientX;
    lastY = e.clientY;
    canvas.setPointerCapture?.(e.pointerId);
    if (handlers.isSteerMode()) steerAtEvent(e);
  });

  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    if (isDragMotion(dx, dy)) moved = true;
    lastX = e.clientX;
    lastY = e.clientY;
    if (handlers.isSteerMode()) {
      steerAtEvent(e);
    } else {
      handlers.onOrbit(-dx * ORBIT_SENSITIVITY, dy * ORBIT_SENSITIVITY);
    }
  });

  canvas.addEventListener("pointerup", (e) => {
    if (!dragging) return;
    dragging = false;
    if (!moved && !handlers.isSteerMode()) steerAtEvent(e);
  });

  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    handlers.onZoom(wheelZoomFactor(e.deltaY));
  }, { passive: false });
}
