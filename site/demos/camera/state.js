// state.js — the camera demo's page state, read from and written to the URL
// hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #f=8           aperture f/8 (default f/2)
//   #t=250         shutter 1/250 s (default 1/30)
//   #iso=100       sensitivity ISO 100 (default 800)
//   #day           daylight through the window (default: night, bulb only)
//   #nobloom       switch the bloom off
//   #nofloat       behave like a browser without float render targets

/** The dial positions the page offers. */
export const APERTURES = Object.freeze([1.4, 2, 2.8, 4, 5.6, 8, 11, 16]);
export const SHUTTERS = Object.freeze([4, 8, 15, 30, 60, 125, 250, 500, 1000]);
export const ISOS = Object.freeze([100, 200, 400, 800, 1600, 3200]);

/** The two exposures the page suggests: one for the room, one for the window. */
export const PRESETS = Object.freeze({
  room: Object.freeze({ aperture: 2, shutter: 30, iso: 800 }),
  window: Object.freeze({ aperture: 8, shutter: 250, iso: 100 }),
});

const DEFAULTS = Object.freeze({ ...PRESETS.room, daylight: false, bloom: true, noFloat: false });

function pick(list, raw, fallback) {
  const v = Number(raw);
  return list.includes(v) ? v : fallback;
}

/**
 * @param {string} hash e.g. "#f=8&t=250&iso=100&day"
 * @returns {{ aperture: number, shutter: number, iso: number, daylight: boolean, bloom: boolean, noFloat: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  return {
    aperture: pick(APERTURES, p.get("f"), DEFAULTS.aperture),
    shutter: pick(SHUTTERS, p.get("t"), DEFAULTS.shutter),
    iso: pick(ISOS, p.get("iso"), DEFAULTS.iso),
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
  if (s.daylight) p.push("day");
  if (!s.bloom) p.push("nobloom");
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}

/** Which preset `state`'s dials match, or `null`. */
export function presetOf(state) {
  for (const [name, d] of Object.entries(PRESETS)) {
    if (d.aperture === state.aperture && d.shutter === state.shutter && d.iso === state.iso) return name;
  }
  return null;
}
