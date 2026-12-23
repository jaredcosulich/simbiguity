// touch-walk.js — Multi-touch virtual thumb-stick walking and drag-look overlay
// for walkable 3D demos (Flagship Room, Walk, House).
//
// Only handles `pointerType === "touch"` events so desktop mouse drag-look
// stays unchanged. Pure geometry helpers (`regionFor`, `stickVector`,
// `combineMoveVectors`) are exported for deterministic Node unit tests.

/** Default thumb-stick deflection radius in CSS pixels. */
export const STICK_RADIUS_PX = 56;

/** Default normalised inner dead-zone fraction (deflections below this stay still). */
export const STICK_DEAD_ZONE = 0.15;

/** Horizontal canvas fraction reserved for the bottom-left virtual thumb-stick. */
export const STICK_REGION_W_FRAC = 0.35;

/** Vertical canvas fraction (measured from the bottom) reserved for the thumb-stick. */
export const STICK_REGION_H_FRAC = 0.45;

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

/**
 * Classifies a canvas-local touch point `(x, y)` inside a `w × h` viewport as
 * `"stick"` (bottom-left 35 % × 45 % region) or `"look"` (everywhere else).
 * @param {number} x
 * @param {number} y
 * @param {number} w
 * @param {number} h
 * @returns {"stick" | "look"}
 */
export function regionFor(x, y, w, h) {
  if (!(w > 0) || !(h > 0) || !Number.isFinite(x) || !Number.isFinite(y)) {
    return "look";
  }
  if (x >= 0 && x <= w * STICK_REGION_W_FRAC && y >= h * (1 - STICK_REGION_H_FRAC) && y <= h) {
    return "stick";
  }
  return "look";
}

/**
 * Converts a thumb-stick displacement `(dx, dy)` in CSS pixels into an analog
 * `{ forward, strafe }` movement vector in `[-1, 1]`.
 *
 * Screen `+y` points down, so dragging up (`dy < 0`) produces positive `forward`;
 * dragging right (`dx > 0`) produces positive `strafe`. Deflections inside
 * `deadZone` return `{ forward: 0, strafe: 0 }`.
 * @param {number} dx
 * @param {number} dy
 * @param {number} [radius]
 * @param {number} [deadZone]
 * @returns {{ forward: number, strafe: number }}
 */
export function stickVector(dx, dy, radius = STICK_RADIUS_PX, deadZone = STICK_DEAD_ZONE) {
  if (!(radius > 0) || !Number.isFinite(dx) || !Number.isFinite(dy)) {
    return { forward: 0, strafe: 0 };
  }
  const dz = clamp(Number.isFinite(deadZone) ? deadZone : STICK_DEAD_ZONE, 0, 0.99);
  const dist = Math.hypot(dx, dy);
  if (!(dist > 0)) return { forward: 0, strafe: 0 };
  const norm = Math.min(1, dist / radius);
  if (norm < dz) return { forward: 0, strafe: 0 };
  const mag = clamp((norm - dz) / (1 - dz), 0, 1);
  const ux = dx / dist;
  const uy = dy / dist;
  return {
    forward: clamp(-uy * mag, -1, 1) || 0,
    strafe: clamp(ux * mag, -1, 1) || 0,
  };
}

/**
 * Sums keyboard and touch movement axes and clamps each axis to `[-1, 1]`.
 * @param {number} keyForward
 * @param {number} keyStrafe
 * @param {number} touchForward
 * @param {number} touchStrafe
 * @returns {[number, number]}
 */
export function combineMoveVectors(keyForward, keyStrafe, touchForward, touchStrafe) {
  return [
    clamp((Number(keyForward) || 0) + (Number(touchForward) || 0), -1, 1),
    clamp((Number(keyStrafe) || 0) + (Number(touchStrafe) || 0), -1, 1),
  ];
}

function createStickOverlay(canvas, { radius, visible, doc }) {
  const host = canvas?.parentElement;
  if (!host || typeof doc?.createElement !== "function") return null;
  const size = Math.max(48, Math.round(radius * 2));
  const knobSize = Math.max(48, Math.round(radius * 0.86));
  const ring = doc.createElement("div");
  ring.className = "touch-walk-stick";
  ring.dataset.touchStick = "true";
  ring.setAttribute("aria-label", "Virtual walking thumb-stick");
  ring.hidden = !visible;
  Object.assign(ring.style, {
    position: "absolute",
    left: "16px",
    bottom: "16px",
    width: `${size}px`,
    height: `${size}px`,
    borderRadius: "50%",
    border: "2px solid rgba(255, 255, 255, 0.55)",
    background: "rgba(12, 14, 20, 0.32)",
    boxShadow: "0 2px 10px rgba(0, 0, 0, 0.35)",
    pointerEvents: "none",
    display: visible ? "grid" : "none",
    placeItems: "center",
    zIndex: "6",
    userSelect: "none",
  });
  const knob = doc.createElement("div");
  knob.className = "touch-walk-knob";
  knob.dataset.touchKnob = "true";
  Object.assign(knob.style, {
    width: `${knobSize}px`,
    height: `${knobSize}px`,
    borderRadius: "50%",
    background: "rgba(255, 255, 255, 0.72)",
    border: "1px solid rgba(0, 0, 0, 0.25)",
    transform: "translate(0px, 0px)",
    transition: "transform 40ms linear",
  });
  ring.appendChild(knob);
  host.appendChild(ring);
  return { ring, knob };
}

/**
 * Wires multi-touch virtual thumb-stick walking and drag-look onto `canvas`.
 *
 * - First touch inside the bottom-left 35 % × 45 % region drives the analog
 *   thumb-stick and invokes `onMove(forward, strafe)`.
 * - Any other touch drags to look and invokes `onLook(dYaw, dPitch)` scaled by
 *   `lookRadPerPx` (or degrees-per-px when the caller passes its demo constant).
 * - Only `pointerType === "touch"` events are handled; mouse drag-look stays
 *   untouched.
 */
export function bindTouchWalk(
  canvas,
  {
    onMove = null,
    onLook = null,
    onTouchStart = null,
    lookRadPerPx = 0.005,
    visible = false,
    radius = STICK_RADIUS_PX,
    deadZone = STICK_DEAD_ZONE,
    doc = globalThis.document,
  } = {},
) {
  const overlay = createStickOverlay(canvas, { radius, visible, doc });
  let stickId = null;
  let stickOrigin = { x: 0, y: 0 };
  let lookId = null;
  let lookPrev = { x: 0, y: 0 };
  let current = { forward: 0, strafe: 0 };

  const setKnobOffset = (dx, dy) => {
    if (!overlay?.knob) return;
    const dist = Math.hypot(dx, dy);
    const scale = dist > radius && dist > 0 ? radius / dist : 1;
    overlay.knob.style.transform = `translate(${(dx * scale).toFixed(1)}px, ${(dy * scale).toFixed(1)}px)`;
  };

  const updateMove = (vec) => {
    current = vec;
    onMove?.(vec.forward, vec.strafe);
  };

  const setVisible = (next) => {
    if (!overlay?.ring) return;
    const show = Boolean(next);
    overlay.ring.hidden = !show;
    overlay.ring.style.display = show ? "grid" : "none";
  };

  const onPointerDown = (e) => {
    if (e.pointerType !== "touch") return;
    onTouchStart?.();
    const rect = canvas.getBoundingClientRect?.() ?? {
      left: 0,
      top: 0,
      width: canvas.clientWidth || 1,
      height: canvas.clientHeight || 1,
    };
    const localX = e.clientX - rect.left;
    const localY = e.clientY - rect.top;
    const region = regionFor(localX, localY, rect.width, rect.height);
    if (region === "stick" && stickId === null) {
      stickId = e.pointerId;
      stickOrigin = { x: e.clientX, y: e.clientY };
      setVisible(true);
      setKnobOffset(0, 0);
      canvas.setPointerCapture?.(e.pointerId);
      updateMove({ forward: 0, strafe: 0 });
    } else if (lookId === null) {
      lookId = e.pointerId;
      lookPrev = { x: e.clientX, y: e.clientY };
      canvas.setPointerCapture?.(e.pointerId);
    }
  };

  const onPointerMove = (e) => {
    if (e.pointerType !== "touch") return;
    if (e.pointerId === stickId) {
      const dx = e.clientX - stickOrigin.x;
      const dy = e.clientY - stickOrigin.y;
      setKnobOffset(dx, dy);
      updateMove(stickVector(dx, dy, radius, deadZone));
    } else if (e.pointerId === lookId) {
      const dx = e.clientX - lookPrev.x;
      const dy = e.clientY - lookPrev.y;
      lookPrev = { x: e.clientX, y: e.clientY };
      onLook?.(-dx * lookRadPerPx, -dy * lookRadPerPx);
    }
  };

  const onPointerEnd = (e) => {
    if (e.pointerType !== "touch") return;
    if (e.pointerId === stickId) {
      stickId = null;
      setKnobOffset(0, 0);
      updateMove({ forward: 0, strafe: 0 });
    } else if (e.pointerId === lookId) {
      lookId = null;
    }
  };

  canvas.addEventListener("pointerdown", onPointerDown);
  canvas.addEventListener("pointermove", onPointerMove);
  canvas.addEventListener("pointerup", onPointerEnd);
  canvas.addEventListener("pointercancel", onPointerEnd);

  return {
    getVector: () => ({ ...current }),
    isActive: () => current.forward !== 0 || current.strafe !== 0,
    setVisible,
    overlay: overlay?.ring ?? null,
    destroy() {
      canvas.removeEventListener("pointerdown", onPointerDown);
      canvas.removeEventListener("pointermove", onPointerMove);
      canvas.removeEventListener("pointerup", onPointerEnd);
      canvas.removeEventListener("pointercancel", onPointerEnd);
      overlay?.ring?.remove?.();
    },
  };
}
