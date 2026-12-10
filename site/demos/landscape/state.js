// state.js — URL hash state for the outdoor landscape demo.

export const DEFAULTS = Object.freeze({
  hour: 12.0,
  turbidity: 2.0,
  view: "walk",
  world: "hills",
  rings: false,
  noFloat: false,
});

export const CHOICES = Object.freeze({
  view: ["walk", "fly"],
  world: ["hills", "empty"],
});

export function clampHour(h) {
  return Number.isFinite(h) ? Math.min(20.0, Math.max(5.5, h)) : DEFAULTS.hour;
}

export function clampTurbidity(t) {
  return Number.isFinite(t) ? Math.min(8.0, Math.max(1.7, t)) : DEFAULTS.turbidity;
}

export function stateFromHash(hash) {
  const s = { ...DEFAULTS };
  const raw = (hash || "").replace(/^#/, "");
  if (!raw) return s;
  const params = new URLSearchParams(raw);
  if (params.has("hour")) s.hour = clampHour(Number(params.get("hour")));
  if (params.has("turbidity")) s.turbidity = clampTurbidity(Number(params.get("turbidity")));
  const v = params.get("view");
  if (CHOICES.view.includes(v)) s.view = v;
  const w = params.get("world");
  if (CHOICES.world.includes(w)) s.world = w;
  if (params.has("rings")) {
    const r = params.get("rings");
    s.rings = r === "1" || r === "true" || r === "on";
  }
  if (params.has("nofloat")) {
    const nf = params.get("nofloat");
    s.noFloat = nf === "1" || nf === "true";
  }
  return s;
}

export function hashFromState(state) {
  const params = new URLSearchParams();
  if (Math.abs(state.hour - DEFAULTS.hour) > 1e-3) params.set("hour", state.hour.toFixed(2));
  if (Math.abs(state.turbidity - DEFAULTS.turbidity) > 1e-3) params.set("turbidity", state.turbidity.toFixed(1));
  if (state.view !== DEFAULTS.view) params.set("view", state.view);
  if (state.world !== DEFAULTS.world) params.set("world", state.world);
  if (state.rings) params.set("rings", "1");
  if (state.noFloat) params.set("nofloat", "1");
  const str = params.toString();
  return str ? `#${str}` : "";
}
