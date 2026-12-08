// readouts.js — the text under the materials picture: how many lights, the
// bulb's lumens and candela, how far away it hangs, the lux it puts on the
// spheres and the camera exposure. Pure: no DOM, so it is tested in Node.

/** `x` with exactly `digits` decimals and thousands separators, e.g. 1,234.5. */
export function fmt(x, digits = 1) {
  return x.toLocaleString("en", { maximumFractionDigits: digits, minimumFractionDigits: digits });
}

/**
 * The readout strings for one frame. Distance and lux only make sense for
 * the single bulb (each ring light is at a different distance), so the
 * ring shows a dash there.
 * @param {{ lights: number, lumens: number, candela: number, lux: number, ev100: number }} r
 * @param {{ distance: number, lights: number }} state
 */
export function readoutText(r, state) {
  const single = state.lights === 1;
  return {
    lights: String(r.lights),
    lumens: `${fmt(r.lumens, 0)} lm`,
    candela: `${fmt(r.candela)} cd`,
    distance: single ? `${fmt(state.distance)} m` : "—",
    lux: single ? `${fmt(r.lux)} lx` : "—",
    ev: `EV ${fmt(r.ev100, 0)}`,
  };
}

/**
 * What the page says after asking the decoder to take a ninth light:
 * the refusal reason (the expected outcome), or a warning if it was
 * somehow accepted.
 * @param {string|null} reason
 */
export function ninthVerdict(reason) {
  return reason
    ? { text: `Refused: ${reason}.`, error: true }
    : { text: "Accepted (this should not happen).", error: false };
}

/**
 * Formats the progressive path-tracer progress readout.
 * @param {number} progress fractional samples per pixel
 * @param {number} targetSpp target samples per pixel
 */
export function photoProgressText(progress, targetSpp) {
  const p = Math.max(0, Number.isFinite(progress) ? progress : 0);
  if (p >= targetSpp && targetSpp >= 16) return `${Math.round(p)} spp — converged`;
  if (p < 1) return `${fmt(p, 2)} spp — tracing…`;
  const goal = Math.max(targetSpp, 32);
  return `${fmt(p, 1)} / ${goal} spp — tracing…`;
}
