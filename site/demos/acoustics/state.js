// The demo's settings, read from and written to the URL hash so any moment
// can be linked to: e.g. #x=13&door=open&hallFloor=oak.

export const DEFAULTS = Object.freeze({
  x: 5,               // where the listener stands, metres from the hall's far wall
  door: "closed",     // "open" or "closed"
  hallLength: 10, hallWidth: 8, hallHeight: 5,
  hallFloor: "slate", hallWalls: "brick", hallCeiling: "oak",
  libLength: 8, libWidth: 8, libHeight: 3,
  libFloor: "wool-carpet", libWalls: "oak", libCeiling: "lime-plaster",
});

const NUMBERS = {
  x: [0.3, 40],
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
  state.door = params.get("door") === "open" ? "open" : "closed";
  state.x = Math.min(state.x, state.hallLength + state.libLength - 0.3);
  return state;
}

/** The shortest hash that reproduces `state`. */
export function hashFromState(state) {
  const parts = [];
  for (const key of Object.keys(DEFAULTS)) {
    if (state[key] !== DEFAULTS[key]) parts.push(`${key}=${state[key]}`);
  }
  return parts.length ? `#${parts.join("&")}` : "";
}
