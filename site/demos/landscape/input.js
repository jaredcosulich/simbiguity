// input.js — Pointer drag look-around and WASD/arrow movement helpers for the
// outdoor landscape demo.

/** Keyboard codes claimed by walking/flying movement. */
export const WALK_KEYS = Object.freeze(new Set([
  "KeyW", "KeyA", "KeyS", "KeyD", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight",
]));

/** Radians turned per CSS pixel dragged on the canvas. */
export const LOOK_RAD_PER_PX = 0.005;

/** Radians per second turned while holding Left/Right arrow keys. */
export const KEY_TURN_RAD_PER_SEC = 1.4;

/** Whether `code` is a movement key handled by the landscape demo. Pure. */
export function isWalkKey(code) {
  return WALK_KEYS.has(code);
}

/** Converts a pointer drag `(dx, dy)` in CSS pixels into `[dYaw, dPitch]` radians. Pure. */
export function lookDelta(dx, dy) {
  return [-dx * LOOK_RAD_PER_PX, -dy * LOOK_RAD_PER_PX];
}

/**
 * Computes normalized movement axes from a set of held key codes. Pure.
 * @param {Iterable<string>} held
 * @returns {{ forward: number, strafe: number, turn: number }}
 */
export function walkInput(held) {
  const keys = held instanceof Set ? held : new Set(held);
  const forward = (keys.has("KeyW") || keys.has("ArrowUp") ? 1 : 0)
    - (keys.has("KeyS") || keys.has("ArrowDown") ? 1 : 0);
  const strafe = (keys.has("KeyD") ? 1 : 0) - (keys.has("KeyA") ? 1 : 0);
  const turn = (keys.has("ArrowLeft") ? 1 : 0) - (keys.has("ArrowRight") ? 1 : 0);
  return { forward, strafe, turn };
}

/**
 * Binds pointer-drag look-around on `canvas`, calling `onLook(dYaw, dPitch)`.
 */
export function bindDragLook(canvas, onLook) {
  let dragging = null;
  canvas.addEventListener("pointerdown", (e) => {
    if (canvas.setPointerCapture) canvas.setPointerCapture(e.pointerId);
    dragging = { id: e.pointerId, x: e.clientX, y: e.clientY };
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!dragging || dragging.id !== e.pointerId) return;
    const dx = e.clientX - dragging.x;
    const dy = e.clientY - dragging.y;
    dragging.x = e.clientX;
    dragging.y = e.clientY;
    onLook(...lookDelta(dx, dy));
  });
  const endDrag = (e) => {
    if (dragging && dragging.id === e.pointerId) dragging = null;
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
}

/**
 * Binds WASD/arrow keyboard walking on `win`, calling `onStep(input, dt)` on
 * each animation frame while at least one movement key is held.
 */
export function bindWalkKeys(win, onStep, { raf = requestAnimationFrame, now = () => performance.now() } = {}) {
  const held = new Set();
  let rafId = 0;
  let lastNow = 0;

  function stepLoop(ts) {
    rafId = 0;
    if (held.size === 0) return;
    const dt = Math.min(0.05, Math.max(0.004, (ts - lastNow) / 1000));
    lastNow = ts;
    onStep(walkInput(held), dt);
    rafId = raf(stepLoop);
  }

  win.addEventListener("keydown", (e) => {
    if (!isWalkKey(e.code) || e.target?.tagName === "INPUT") return;
    e.preventDefault();
    held.add(e.code);
    if (!rafId) {
      lastNow = now();
      rafId = raf(stepLoop);
    }
  });
  win.addEventListener("keyup", (e) => {
    held.delete(e.code);
  });
  win.addEventListener("blur", () => {
    held.clear();
  });
}
