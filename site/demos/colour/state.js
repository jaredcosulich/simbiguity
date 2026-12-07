// The colour demo's state and its URL hash: which scene, which light and how
// much a pigment has aged. Pure functions, so they are tested without a page.

export const SCENES = Object.freeze(["metamerism", "mixing", "blackbody", "fading", "palette"]);

// The light dial's stops, from candle to daylight. 0 kelvin means CIE D65.
export const LIGHTS = Object.freeze([1900, 2200, 2856, 4000, 0]);

export const DEFAULT_STATE = Object.freeze({ scene: "metamerism", light: 1, fade: 50 });

// Clamps a number to an integer in [lo, hi], or returns `fallback`.
function intIn(text, lo, hi, fallback) {
  const n = Number(text);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(hi, Math.max(lo, Math.round(n)));
}

// Reads `#scene=mixing&light=4&fade=30`; anything missing or wrong keeps its default.
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const scene = SCENES.includes(p.get("scene")) ? p.get("scene") : DEFAULT_STATE.scene;
  return {
    scene,
    light: p.has("light") ? intIn(p.get("light"), 0, LIGHTS.length - 1, DEFAULT_STATE.light) : DEFAULT_STATE.light,
    fade: p.has("fade") ? intIn(p.get("fade"), 0, 100, DEFAULT_STATE.fade) : DEFAULT_STATE.fade,
  };
}

// The hash for `state`, leaving out values that are at their defaults.
export function hashFromState(state) {
  const p = new URLSearchParams();
  if (state.scene !== DEFAULT_STATE.scene) p.set("scene", state.scene);
  if (state.light !== DEFAULT_STATE.light) p.set("light", String(state.light));
  if (state.fade !== DEFAULT_STATE.fade) p.set("fade", String(state.fade));
  const s = p.toString();
  return s ? `#${s}` : "";
}

// The kelvin value the bridge takes for dial stop `index` (0 = daylight).
export function kelvinOf(index) {
  return LIGHTS[Math.min(LIGHTS.length - 1, Math.max(0, index))];
}

// An SVG polyline's points for a curve of values in [0, 1], drawn into a
// `width` × `height` box with y up.
export function polyline(values, width, height, top = 1) {
  const n = values.length;
  return values
    .map((v, i) => `${((i / (n - 1)) * width).toFixed(1)},${(height - (v / top) * height).toFixed(1)}`)
    .join(" ");
}
