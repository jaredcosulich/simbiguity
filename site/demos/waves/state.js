// The demo's settings, read from and written to the URL hash so any view
// can be linked to: e.g. #pipe=closed&d=0.12&courant=0.95.

export const VIEWS = Object.freeze(["string", "pipe", "tank"]);
export const STRING_PRESETS = Object.freeze(["guitar", "piano"]);
export const TANK_PRESETS = Object.freeze(["slits", "drum", "rect"]);
export const DRUM_STRIKES = Object.freeze(["off-centre", "centre"]);

export const DEFAULTS = Object.freeze({
  view: "string",       // which panel is showing
  string: "guitar",     // "guitar" (110 Hz) or "piano" (C4 steel wire)
  pluck: 0.2,           // pluck point, as a fraction of the string's length
  pipe: "open",         // "open" or "closed" (stopped at the left end)
  pipeLength: 0.6,      // metres
  tank: "slits",        // "slits", "drum", or "rect"
  strike: "off-centre", // "off-centre" or "centre" (circular drum)
  d: 0.2,               // slit separation, metres
  courant: 0.6,         // ripple tank Courant number c·dt/h
});

const PIANO_DEFAULT_PLUCK = 0.14;

function defaultPluckFor(string) {
  return string === "piano" ? PIANO_DEFAULT_PLUCK : DEFAULTS.pluck;
}

const RANGES = {
  pluck: [0.05, 0.5],
  pipeLength: [0.2, 1.5],
  d: [0.08, 0.4],
  courant: [0.1, 1.2],
};

function number(raw, key) {
  const v = Number.parseFloat(raw);
  if (!Number.isFinite(v)) return DEFAULTS[key];
  const [lo, hi] = RANGES[key];
  return Math.min(hi, Math.max(lo, v));
}

export function stateFromHash(hash) {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  // Without an explicit view, a link that sets a pipe or tank setting opens that panel.
  let view = params.get("view");
  if (!VIEWS.includes(view)) {
    if (params.has("d") || params.has("courant") || params.has("tank") || params.has("strike")) view = "tank";
    else if (params.has("pipe") || params.has("length")) view = "pipe";
    else view = DEFAULTS.view;
  }
  const rawString = params.get("string");
  const string = STRING_PRESETS.includes(rawString) ? rawString : DEFAULTS.string;
  const rawTank = params.get("tank");
  const tank = TANK_PRESETS.includes(rawTank) ? rawTank : DEFAULTS.tank;
  const rawStrike = params.get("strike");
  const strike = DRUM_STRIKES.includes(rawStrike) ? rawStrike : DEFAULTS.strike;
  const defaultPluck = defaultPluckFor(string);
  return {
    view,
    string,
    pluck: params.has("pluck") ? number(params.get("pluck"), "pluck") : defaultPluck,
    pipe: params.get("pipe") === "closed" ? "closed" : "open",
    pipeLength: params.has("length") ? number(params.get("length"), "pipeLength") : DEFAULTS.pipeLength,
    tank,
    strike,
    d: params.has("d") ? number(params.get("d"), "d") : DEFAULTS.d,
    courant: params.has("courant") ? number(params.get("courant"), "courant") : DEFAULTS.courant,
  };
}

export function hashFromState(state) {
  const parts = [];
  const string = STRING_PRESETS.includes(state.string) ? state.string : DEFAULTS.string;
  if (state.view && state.view !== DEFAULTS.view) parts.push(`view=${state.view}`);
  if (string !== DEFAULTS.string) parts.push(`string=${string}`);
  if (state.pluck !== defaultPluckFor(string)) parts.push(`pluck=${state.pluck}`);
  if (state.pipe === "closed") parts.push("pipe=closed");
  if (state.pipeLength !== DEFAULTS.pipeLength) parts.push(`length=${state.pipeLength}`);
  if (state.tank && state.tank !== DEFAULTS.tank) parts.push(`tank=${state.tank}`);
  if (state.strike && state.strike !== DEFAULTS.strike) parts.push(`strike=${state.strike}`);
  if (state.d !== DEFAULTS.d) parts.push(`d=${state.d}`);
  if (state.courant !== DEFAULTS.courant) parts.push(`courant=${state.courant}`);
  return parts.length ? `#${parts.join("&")}` : "";
}
