// state.js — the "camera obscura" demo's page state, read from and written
// to the URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #hole=10        the hole's diameter, mm (0.2 to 50; default 2.44)
//   #screen=2       the screen's distance from the hole, m (1 to 4; default 3)
//   #sky=dusk       the garden's light: sunny (default), overcast, dusk, moonlight
//   #eyes=adjusted  eyes adjusted to the dark (default: just walked in)
//   #nofloat        behave like a browser without float render targets

import { OBSCURA_SKIES } from "../../js/obscura-bridge.js";

/** The sliders' ranges (HOLE_MIN/MAX and SCREEN_MIN/MAX in obscura_scene.rs). */
export const HOLE_MIN_MM = 0.2;
export const HOLE_MAX_MM = 50;
export const SCREEN_MIN_M = 1;
export const SCREEN_MAX_M = 4;

const DEFAULTS = Object.freeze({ holeMm: 2.44, screenM: 3, sky: "sunny", adjusted: false, noFloat: false });

const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x));

/**
 * @param {string} hash e.g. "#hole=10&screen=2"
 * @returns {{ holeMm: number, screenM: number, sky: string, adjusted: boolean, noFloat: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const hole = Number(p.get("hole"));
  const screen = Number(p.get("screen"));
  const sky = p.get("sky");
  return {
    holeMm: p.has("hole") && Number.isFinite(hole) && hole > 0 ? clamp(hole, HOLE_MIN_MM, HOLE_MAX_MM) : DEFAULTS.holeMm,
    screenM: p.has("screen") && Number.isFinite(screen) ? clamp(screen, SCREEN_MIN_M, SCREEN_MAX_M) : DEFAULTS.screenM,
    sky: OBSCURA_SKIES.includes(sky) ? sky : DEFAULTS.sky,
    adjusted: p.get("eyes") === "adjusted",
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  if (s.holeMm !== DEFAULTS.holeMm) p.push(`hole=${s.holeMm}`);
  if (s.screenM !== DEFAULTS.screenM) p.push(`screen=${s.screenM}`);
  if (s.sky !== DEFAULTS.sky) p.push(`sky=${s.sky}`);
  if (s.adjusted) p.push("eyes=adjusted");
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}

/** The hole slider's position (log₁₀ mm) for `holeMm`. */
export function sliderFromHole(holeMm) {
  return Math.log10(holeMm);
}

/** The hole (mm) for slider position `v` (log₁₀ mm), to two significant figures. */
export function holeFromSlider(v) {
  const mm = clamp(10 ** Number(v), HOLE_MIN_MM, HOLE_MAX_MM);
  return Number(mm.toPrecision(2));
}

/** The screen distance (m) for slider position `v`, to the nearest 5 cm. */
export function screenFromSlider(v) {
  return clamp(Math.round(Number(v) * 20) / 20, SCREEN_MIN_M, SCREEN_MAX_M);
}
