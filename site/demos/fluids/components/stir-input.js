// Dragging on the tank stirs it: the drag's speed becomes the push.

/** The fastest stir passed on, picture-widths per second (a flick is not a jet engine). */
export const MAX_STIR = 3;

/** Clamps a stir speed to ±MAX_STIR. */
export function clamp(v) {
  return Math.max(-MAX_STIR, Math.min(MAX_STIR, v));
}

/**
 * The stir between two pointer samples. Positions are fractions of the
 * picture (y down) and times in seconds; the vertical speed is rescaled to
 * picture-widths so a diagonal drag pushes diagonally on a wide tank.
 * @param {{ fx: number, fy: number, t: number }} prev
 * @param {{ fx: number, fy: number, t: number }} p
 * @param {number} aspect the picture's height / width
 * @returns {{ fx: number, fy: number, vx: number, vy: number }}
 */
export function stirFromDrag(prev, p, aspect) {
  const dt = Math.max(1 / 240, p.t - prev.t);
  return {
    fx: p.fx,
    fy: p.fy,
    vx: clamp((p.fx - prev.fx) / dt),
    vy: clamp(((p.fy - prev.fy) * aspect) / dt),
  };
}

/** Dye dropped per stroke sample. */
const STROKE_DYE = 0.15;

/** Wires pointer drags on `canvas` to `getTank().stir(...)`. */
export function bindStir(canvas, getTank) {
  let prev = null;
  const at = (e) => {
    const r = canvas.getBoundingClientRect();
    return { fx: (e.clientX - r.left) / r.width, fy: (e.clientY - r.top) / r.height, t: e.timeStamp / 1000, aspect: r.height / r.width };
  };
  canvas.addEventListener("pointerdown", (e) => {
    prev = at(e);
    canvas.setPointerCapture(e.pointerId);
  });
  canvas.addEventListener("pointerup", () => { prev = null; });
  canvas.addEventListener("pointermove", (e) => {
    if (!prev) return;
    const p = at(e);
    const s = stirFromDrag(prev, p, p.aspect);
    getTank().stir(s.fx, s.fy, s.vx, s.vy, STROKE_DYE);
    prev = p;
  });
}
