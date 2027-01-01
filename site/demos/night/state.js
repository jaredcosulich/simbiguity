// state.js — the "night vision" demo's page state, read from and written to
// the URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #mode=lamp     which view: chart (default), lamp or hall
//   #lux=0.05      the chart's light, lux (0.01 to 500; default 0.5)
//   #lamp=off      the lamp in lamp mode (default on)
//   #vision=off    see it like a camera instead of an eye (default on)
//   #t=30          hold the walk into the dark at 30 s (hall mode)
//   #nofloat       behave like a browser without float render targets

import { NIGHT_MODES } from "../../js/engines/render.js";

/** The slider's range, lux (LUX_MIN and LUX_MAX in night_scene.rs). */
export const LUX_MIN = 0.01;
export const LUX_MAX = 500;

const DEFAULTS = Object.freeze({ mode: "chart", lux: 0.5, lamp: true, vision: true, t: null, noFloat: false });

/**
 * @param {string} hash e.g. "#mode=hall&t=30"
 * @returns {{ mode: string, lux: number, lamp: boolean, vision: boolean, t: number | null, noFloat: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const mode = p.get("mode");
  const lux = Number(p.get("lux"));
  const t = Number(p.get("t"));
  return {
    mode: NIGHT_MODES.includes(mode) ? mode : DEFAULTS.mode,
    lux: p.has("lux") && Number.isFinite(lux) && lux > 0 ? Math.min(LUX_MAX, Math.max(LUX_MIN, lux)) : DEFAULTS.lux,
    lamp: p.get("lamp") !== "off",
    vision: p.get("vision") !== "off",
    t: p.has("t") && Number.isFinite(t) && t >= 0 ? t : DEFAULTS.t,
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  if (s.mode !== DEFAULTS.mode) p.push(`mode=${s.mode}`);
  if (s.lux !== DEFAULTS.lux) p.push(`lux=${s.lux}`);
  if (!s.lamp) p.push("lamp=off");
  if (!s.vision) p.push("vision=off");
  if (s.t !== null) p.push(`t=${s.t}`);
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}

/** The slider position (log₁₀ lux) for `lux`. */
export function sliderFromLux(lux) {
  return Math.log10(lux);
}

/** The lux for slider position `v` (log₁₀ lux), rounded to two significant figures. */
export function luxFromSlider(v) {
  const lux = Math.min(LUX_MAX, Math.max(LUX_MIN, 10 ** Number(v)));
  return Number(lux.toPrecision(2));
}
