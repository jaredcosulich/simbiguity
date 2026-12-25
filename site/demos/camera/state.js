// state.js — the camera demo's page state, read from and written to the URL
// hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #f=8           aperture f/8 (default f/2)
//   #t=250         shutter 1/250 s (default 1/30)
//   #iso=100       sensitivity ISO 100 (default 800)
//   #focus=1.65    focus distance in metres (default 3.1)
//   #af            autofocus on the crosshair
//   #grade=daylight colour-grading 3D LUT preset (neutral | daylight | overcast)
//   #mode=ap       aperture-priority exposure metering (default: manual)
//   #blades=6      aperture diaphragm blade count for glare (0 = off, 5..9; default 9)
//   #day           daylight through the window (default: night, bulb only)
//   #nobloom       switch the bloom off
//   #nofloat       behave like a browser without float render targets

/** The dial positions the page offers. */
export const APERTURES = Object.freeze([1.4, 1.8, 2, 2.8, 4, 5.6, 8, 11, 16]);
export const SHUTTERS = Object.freeze([4, 8, 15, 30, 60, 125, 250, 500, 1000]);
export const ISOS = Object.freeze([100, 200, 400, 800, 1600, 3200]);
export const GRADINGS = Object.freeze(["neutral", "daylight", "overcast"]);
export const MODES = Object.freeze(["manual", "aperture-priority"]);
export const BLADES = Object.freeze([0, 5, 6, 7, 8, 9]);

/** Numeric exposure mode code passed to WASM `render_camera_set_mode`. */
export function modeCode(name) {
  return name === "aperture-priority" ? 1 : 0;
}

/** Numeric grading LUT code passed to WASM `render_camera_set_lens`. */
export function gradingCode(name) {
  const idx = GRADINGS.indexOf(name);
  return idx >= 0 ? idx : 0;
}

/** Exposure and footage presets (including equivalent-EV comparisons). */
export const PRESETS = Object.freeze({
  room: Object.freeze({ aperture: 2, shutter: 30, iso: 800 }),
  window: Object.freeze({ aperture: 8, shutter: 250, iso: 100 }),
  portrait: Object.freeze({ aperture: 1.8, shutter: 60, iso: 200, focus: 1.65, daylight: true }),
  deep: Object.freeze({ aperture: 16, shutter: 4, iso: 800, focus: 3.1, daylight: true }),
  freeze: Object.freeze({ aperture: 2, shutter: 1000, iso: 3200, focus: 3.1, daylight: true }),
  smear: Object.freeze({ aperture: 16, shutter: 15, iso: 3200, focus: 3.1, daylight: true }),
  grain: Object.freeze({ aperture: 4, shutter: 30, iso: 3200, focus: 3.1, daylight: false }),
});

const DEFAULTS = Object.freeze({
  ...PRESETS.room,
  focus: 3.1,
  autofocus: false,
  grading: "neutral",
  mode: "manual",
  blades: 9,
  daylight: false,
  bloom: true,
  noFloat: false,
});

function pick(list, raw, fallback) {
  const v = Number(raw);
  return list.includes(v) ? v : fallback;
}

function clampFocus(raw, fallback) {
  if (raw == null || raw === "") return fallback;
  const v = Number(raw);
  return Number.isFinite(v) ? Math.max(0.8, Math.min(8.0, Math.round(v * 100) / 100)) : fallback;
}

/**
 * @param {string} hash e.g. "#f=8&t=250&iso=100&day"
 * @returns {{ aperture: number, shutter: number, iso: number, focus: number, autofocus: boolean, grading: string, daylight: boolean, bloom: boolean, noFloat: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const grade = p.get("grade");
  const rawMode = p.get("mode");
  const mode = rawMode === "ap" || rawMode === "aperture-priority"
    ? "aperture-priority"
    : DEFAULTS.mode;
  const rawBlades = p.get("blades");
  return {
    aperture: pick(APERTURES, p.get("f"), DEFAULTS.aperture),
    shutter: pick(SHUTTERS, p.get("t"), DEFAULTS.shutter),
    iso: pick(ISOS, p.get("iso"), DEFAULTS.iso),
    focus: clampFocus(p.get("focus"), DEFAULTS.focus),
    autofocus: p.has("af"),
    grading: GRADINGS.includes(grade) ? grade : DEFAULTS.grading,
    mode,
    blades: rawBlades != null && rawBlades !== "" ? pick(BLADES, rawBlades, DEFAULTS.blades) : DEFAULTS.blades,
    daylight: p.has("day"),
    bloom: !p.has("nobloom"),
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  if (s.aperture !== DEFAULTS.aperture) p.push(`f=${s.aperture}`);
  if (s.shutter !== DEFAULTS.shutter) p.push(`t=${s.shutter}`);
  if (s.iso !== DEFAULTS.iso) p.push(`iso=${s.iso}`);
  if (Math.abs(s.focus - DEFAULTS.focus) > 1e-4) p.push(`focus=${s.focus}`);
  if (s.autofocus) p.push("af");
  if (s.grading !== DEFAULTS.grading) p.push(`grade=${s.grading}`);
  if (s.mode === "aperture-priority") p.push("mode=ap");
  if (s.blades !== DEFAULTS.blades) p.push(`blades=${s.blades}`);
  if (s.daylight) p.push("day");
  if (!s.bloom) p.push("nobloom");
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}

/** Which preset `state`'s dials match, or `null`. */
export function presetOf(state) {
  for (const [name, d] of Object.entries(PRESETS)) {
    const dialsMatch = d.aperture === state.aperture && d.shutter === state.shutter && d.iso === state.iso;
    const focusMatch = d.focus === undefined || Math.abs(d.focus - (state.focus ?? DEFAULTS.focus)) < 0.05;
    const dayMatch = d.daylight === undefined || d.daylight === state.daylight;
    if (dialsMatch && focusMatch && dayMatch) return name;
  }
  return null;
}
