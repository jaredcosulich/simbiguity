// state.js — the sun demo's page state, read from and written to the URL
// hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #place=sydney   london (default), quito, sydney or tromso
//   #date=dec       mar, jun (default), sep or dec; or a moon night of
//                   December 2025: fullmoon (4th), newmoon (19th), crescent (23rd)
//   #hour=9.5       local mean time, 0..24 (default 17)
//   #haze=hazy      crisp, clear (default) or hazy
//   #facing=s       which way the window faces: n, e, s or w (default)
//   #nofloat        behave like a browser without float render targets

import { DATES, FACINGS, HAZES, PLACES } from "../../js/engines/render.js";

const DEFAULTS = Object.freeze({ place: "london", date: "jun", hour: 17, haze: "clear", facing: "w", noFloat: false });

/** Labels for the buttons and readouts. */
export const LABELS = Object.freeze({
  place: { london: "London", quito: "Quito", sydney: "Sydney", tromso: "Tromsø" },
  date: {
    mar: "20 Mar", jun: "21 Jun", sep: "22 Sep", dec: "21 Dec",
    fullmoon: "4 Dec (full moon)", newmoon: "19 Dec (no moon)", crescent: "23 Dec (crescent)",
  },
  haze: { crisp: "Crisp", clear: "Clear", hazy: "Hazy" },
  facing: { n: "N", e: "E", s: "S", w: "W" },
});

/** The choice lists, keyed by state field. */
export const CHOICES = Object.freeze({ place: PLACES, date: DATES, haze: HAZES, facing: FACINGS });

/**
 * @param {string} hash e.g. "#place=sydney&hour=9.5"
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const pick = (key) => (CHOICES[key].includes(p.get(key)) ? p.get(key) : DEFAULTS[key]);
  const hour = Number(p.get("hour"));
  return {
    place: pick("place"),
    date: pick("date"),
    hour: p.has("hour") && Number.isFinite(hour) && hour >= 0 && hour < 24 ? hour : DEFAULTS.hour,
    haze: pick("haze"),
    facing: pick("facing"),
    noFloat: p.has("nofloat"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  for (const key of ["place", "date", "hour", "haze", "facing"]) {
    if (s[key] !== DEFAULTS[key]) p.push(`${key}=${s[key]}`);
  }
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}

/** `hours` (e.g. 17.25) as a clock time "17:15"; "—" for NaN. Pure. */
export function clock(hours) {
  if (!Number.isFinite(hours)) return "—";
  const m = Math.round((((hours % 24) + 24) % 24) * 60);
  const hh = Math.floor(m / 60) % 24;
  return `${String(hh).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}
