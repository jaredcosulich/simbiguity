// state.js — the weather demo's page state, read from and written to the
// URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #sky=storm      seeded (default), clear, overcast or storm (9 pm)
//   #seed=56        the seed for the seeded sky (default 216)
//   #hour=20.5      local mean time, 0..24 (default 9)
//   #place=sydney   london (default), quito, sydney or tromso
//   #date=dec       mar, jun (default), sep or dec (buttons); the sun demo's
//                   moon nights fullmoon, newmoon and crescent work as links
//   #facing=s       which way the window faces: n, e, s or w (default)
//   #t=4            run the curtain and rain 4 s, then hold still (for
//                   screenshots); without it they move continuously
//   #nofloat        behave like a browser without float render targets

import { DATES, FACINGS, PLACES } from "../../js/sun-bridge.js";
import { DEFAULT_SEED, SKIES } from "../../js/weather-bridge.js";

const DEFAULTS = Object.freeze({
  sky: "seeded",
  seed: DEFAULT_SEED,
  hour: 9,
  place: "london",
  date: "jun",
  facing: "w",
  t: null,
  noFloat: false,
});

/** Labels for the buttons. */
export const LABELS = Object.freeze({
  sky: { seeded: "Seeded day", clear: "Clear", overcast: "Overcast", storm: "Storm at 9 pm" },
});

/** The choice lists, keyed by state field. */
export const CHOICES = Object.freeze({ sky: SKIES, place: PLACES, date: DATES, facing: FACINGS });

/**
 * @param {string} hash e.g. "#sky=storm&hour=21"
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const pick = (key) => (CHOICES[key].includes(p.get(key)) ? p.get(key) : DEFAULTS[key]);
  const hour = Number(p.get("hour"));
  const seed = Number(p.get("seed"));
  const t = Number(p.get("t"));
  return {
    sky: pick("sky"),
    seed: p.has("seed") && Number.isInteger(seed) && seed >= 0 && seed < 2 ** 32 ? seed : DEFAULTS.seed,
    hour: p.has("hour") && Number.isFinite(hour) && hour >= 0 && hour < 24 ? hour : DEFAULTS.hour,
    place: pick("place"),
    date: pick("date"),
    facing: pick("facing"),
    t: p.has("t") && Number.isFinite(t) && t >= 0 && t <= 60 ? t : null,
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  for (const key of ["sky", "seed", "hour", "place", "date", "facing"]) {
    if (s[key] !== DEFAULTS[key]) p.push(`${key}=${s[key]}`);
  }
  if (s.t !== null) p.push(`t=${s.t}`);
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}
