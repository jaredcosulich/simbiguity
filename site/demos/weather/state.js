// state.js — the weather demo's page state, read from and written to the
// URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #sky=storm      seeded (default), clear, overcast, storm (9 pm) or shower (1 pm)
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
import { DEFAULT_SEED, SKIES, WEATHER_VIEWS } from "../../js/weather-bridge.js";

/** Time-lapse multipliers offered on the weather demo (0 = paused, 1 = real time). */
export const SPEEDS = Object.freeze(["0", "1", "60", "300"]);

/** Viewpoint choices ("room", "sky", "cloud"). */
export const VIEWS = WEATHER_VIEWS;

const DEFAULTS = Object.freeze({
  sky: "seeded",
  seed: DEFAULT_SEED,
  hour: 9,
  place: "london",
  date: "jun",
  facing: "w",
  view: "room",
  speed: "1",
  alt: null,
  t: null,
  noFloat: false,
});

/** Labels for the buttons. */
export const LABELS = Object.freeze({
  sky: {
    seeded: "Seeded day",
    clear: "Clear",
    overcast: "Overcast",
    storm: "Storm at 9 pm",
    shower: "Shower after lunch",
  },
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
  const alt = Number(p.get("alt"));
  const view = VIEWS.includes(p.get("view")) ? p.get("view") : DEFAULTS.view;
  const speed = SPEEDS.includes(p.get("speed")) ? p.get("speed") : DEFAULTS.speed;
  const out = {
    sky: pick("sky"),
    seed: p.has("seed") && Number.isInteger(seed) && seed >= 0 && seed < 2 ** 32 ? seed : DEFAULTS.seed,
    hour: p.has("hour") && Number.isFinite(hour) && hour >= 0 && hour < 24 ? hour : DEFAULTS.hour,
    place: pick("place"),
    date: pick("date"),
    facing: pick("facing"),
    t: p.has("t") && Number.isFinite(t) && t >= 0 && t <= 60 ? t : null,
    noFloat: p.has("nofloat"),
  };
  if (view !== DEFAULTS.view) out.view = view;
  if (speed !== DEFAULTS.speed) out.speed = speed;
  if (p.has("alt") && Number.isFinite(alt) && alt >= 4 && alt <= 9000) out.alt = alt;
  return out;
}

/** The hash for `state` (defaults left out). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  for (const key of ["sky", "seed", "hour", "place", "date", "facing", "view", "speed"]) {
    if (s[key] !== DEFAULTS[key]) p.push(`${key}=${s[key]}`);
  }
  if (s.alt !== null && s.alt !== undefined) p.push(`alt=${Math.round(s.alt)}`);
  if (s.t !== null) p.push(`t=${s.t}`);
  if (s.noFloat) p.push("nofloat");
  return p.length ? `#${p.join("&")}` : "";
}

/**
 * Default camera altitude (metres) for a viewpoint when the user has not
 * dragged the altitude slider explicitly. Pure.
 * @param {string} mode "room", "sky" or "cloud"
 * @param {{ baseM: number, topM: number } | null | undefined} info
 */
export function defaultAltitudeForView(mode, info) {
  if (mode === "cloud" && info && Number.isFinite(info.baseM) && Number.isFinite(info.topM)) {
    return Math.round(info.baseM + 0.35 * (info.topM - info.baseM));
  }
  return 5;
}

/**
 * Merges a partial control change `patch` into `state`, clearing an explicit
 * `alt` override whenever the viewpoint changes without supplying a new `alt`.
 * Pure.
 */
export function mergeWeatherState(state, patch) {
  const prevView = state.view ?? "room";
  const merged = { ...state, ...patch };
  if ("view" in patch && patch.view !== prevView && !("alt" in patch)) {
    delete merged.alt;
  }
  return merged;
}

/**
 * Advances local mean time `hour` (0..24) by `dt` real seconds at time-lapse
 * multiplier `speed`. Returns `hour` unchanged for paused/real-time (`<= 1`)
 * or non-positive `dt`. Pure.
 */
export function advanceHour(hour, dt, speed) {
  const mult = Number(speed ?? "1");
  if (!(mult > 1) || !(dt > 0) || !Number.isFinite(hour)) return hour;
  const next = (hour + (dt * mult) / 3600) % 24;
  return next < 0 ? next + 24 : next;
}
