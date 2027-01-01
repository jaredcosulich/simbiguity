// The demo's settings, read from and written to the URL hash so any moment
// can be linked to: e.g. #x=13&door=open&hallFloor=oak&source=string.

import { normalizeSource } from "./source-presets.js";

export const DEFAULTS = Object.freeze({
  x: 2,               // where the listener stands along the 20 m house, metres from the west wall
  row: 0,             // 0 = front row (rooms 1–5), 1 = back row (rooms 6–10)
  door: "closed",     // "open" or "closed"
  source: "clock",    // "clock" (physics pendulum) | "string" | "piano" | "open-pipe" | "stopped-pipe" (waves)
  clock: false,       // true when URL asks to probe the physics pendulum escapement on load
  drop: false,        // true when URL asks to simulate a rigid-body book drop on load
  hallLength: 4, hallWidth: 4, hallHeight: 2.6,
  hallFloor: "slate", hallWalls: "brick", hallCeiling: "oak",
  libLength: 4, libWidth: 4, libHeight: 2.6,
  libFloor: "wool-carpet", libWalls: "oak", libCeiling: "lime-plaster",
});

const NUMBERS = {
  x: [0.3, 19.7],
  hallLength: [3, 20], hallWidth: [3, 15], hallHeight: [2.4, 12],
  libLength: [3, 20], libWidth: [3, 15], libHeight: [2.4, 12],
};

const MATERIALS = ["hallFloor", "hallWalls", "hallCeiling", "libFloor", "libWalls", "libCeiling"];

function number(raw, key) {
  const v = Number.parseFloat(raw);
  if (!Number.isFinite(v)) return DEFAULTS[key];
  const [lo, hi] = NUMBERS[key];
  return Math.min(hi, Math.max(lo, v));
}

/** Settings from a URL hash; anything missing or out of range falls back to its default. */
export function stateFromHash(hash) {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const state = { ...DEFAULTS };
  for (const key of Object.keys(NUMBERS)) {
    if (params.has(key)) state[key] = number(params.get(key), key);
  }
  for (const key of MATERIALS) {
    if (params.has(key)) state[key] = params.get(key);
  }
  state.row = params.get("row") === "1" ? 1 : 0;
  state.door = params.get("door") === "open" ? "open" : "closed";
  state.source = normalizeSource(params.get("source"));
  state.clock = params.get("clock") === "1";
  state.drop = params.get("drop") === "1";
  state.x = Math.min(state.x, 19.7);
  return state;
}

/** The shortest hash that reproduces `state`. */
export function hashFromState(state) {
  const parts = [];
  for (const key of Object.keys(DEFAULTS)) {
    if (state[key] !== DEFAULTS[key]) {
      const value = typeof state[key] === "boolean" ? (state[key] ? "1" : "0") : state[key];
      parts.push(`${key}=${value}`);
    }
  }
  return parts.length ? `#${parts.join("&")}` : "";
}
