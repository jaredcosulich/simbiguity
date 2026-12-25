// look.js — looking around with the mouse. Click the view to lock the
// pointer (every move turns); without a lock, dragging turns instead.

/** Degrees of turn per CSS pixel the mouse moves. */
export const LOOK_DEG_PER_PX = 0.2;

/**
 * Turn for a mouse move of `dx`, `dy` CSS pixels: moving right turns
 * right (negative yaw) and moving down looks down (negative pitch).
 * @returns {[number, number]} `[dYawDeg, dPitchDeg]`
 */
export function lookDelta(dx, dy) {
  return [-dx * LOOK_DEG_PER_PX, -dy * LOOK_DEG_PER_PX];
}

/**
 * Wires mouse look on `canvas`, calling `look(dYawDeg, dPitchDeg)`.
 * @param {HTMLCanvasElement} canvas
 * @param {(dYaw: number, dPitch: number) => void} look
 * @param {{ doc?: Document, win?: Window, onInput?: (e: PointerEvent) => void }} [env]
 */
export function bindLook(canvas, look, { doc = document, win = window, onInput = null } = {}) {
  let drag = null;
  canvas.addEventListener("pointerdown", (e) => {
    if (e.pointerType === "touch") return;
    onInput?.(e);
    canvas.focus();
    if (canvas.requestPointerLock) {
      Promise.resolve(canvas.requestPointerLock()).catch(() => {});
    }
    drag = { x: e.clientX, y: e.clientY };
  });
  win.addEventListener("pointerup", (e) => {
    if (e?.pointerType === "touch") return;
    drag = null;
  });
  canvas.addEventListener("pointermove", (e) => {
    if (e.pointerType === "touch") return;
    if (doc.pointerLockElement === canvas) {
      onInput?.(e);
      look(...lookDelta(e.movementX, e.movementY));
    } else if (drag) {
      onInput?.(e);
      look(...lookDelta(e.clientX - drag.x, e.clientY - drag.y));
      drag = { x: e.clientX, y: e.clientY };
    }
  });
}
