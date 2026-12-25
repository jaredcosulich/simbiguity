// state.js — URL hash state for the outdoor landscape demo.

export const DEFAULTS = Object.freeze({
  hour: 12.0,
  turbidity: 2.0,
  rain: 0.55,
  view: "walk",
  world: "hills",
  rings: false,
  noFloat: false,
  air: true,
});

export const CHOICES = Object.freeze({
  view: ["walk", "fly", "path", "cliff", "wet-valley", "fly-2km"],
  world: ["hills", "empty"],
});

export function clampHour(h) {
  return Number.isFinite(h) ? Math.min(20.0, Math.max(5.5, h)) : DEFAULTS.hour;
}

export function clampTurbidity(t) {
  return Number.isFinite(t) ? Math.min(8.0, Math.max(1.7, t)) : DEFAULTS.turbidity;
}

export function clampRain(r) {
  return Number.isFinite(r) ? Math.min(1.0, Math.max(0.0, r)) : DEFAULTS.rain;
}

export function stateFromHash(hash) {
  const s = { ...DEFAULTS };
  const raw = (hash || "").replace(/^#/, "");
  if (!raw) return s;
  const params = new URLSearchParams(raw);
  if (params.has("hour")) s.hour = clampHour(Number(params.get("hour")));
  if (params.has("turbidity")) s.turbidity = clampTurbidity(Number(params.get("turbidity")));
  if (params.has("rain")) s.rain = clampRain(Number(params.get("rain")));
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
  if (params.has("air")) {
    const a = params.get("air");
    s.air = a !== "0" && a !== "false" && a !== "off";
  }
  return s;
}

export function hashFromState(state) {
  const params = new URLSearchParams();
  if (Math.abs(state.hour - DEFAULTS.hour) > 1e-3) params.set("hour", state.hour.toFixed(2));
  if (Math.abs(state.turbidity - DEFAULTS.turbidity) > 1e-3) params.set("turbidity", state.turbidity.toFixed(1));
  if (state.rain !== undefined && Math.abs(state.rain - DEFAULTS.rain) > 1e-3) {
    params.set("rain", state.rain.toFixed(2));
  }
  if (state.view !== DEFAULTS.view) params.set("view", state.view);
  if (state.world !== DEFAULTS.world) params.set("world", state.world);
  if (state.rings) params.set("rings", "1");
  if (state.noFloat) params.set("nofloat", "1");
  if (state.air === false) params.set("air", "0");
  const str = params.toString();
  return str ? `#${str}` : "";
}

/**
 * Optional camera pose override read from `#range=close|far` or
 * `#at=x,z,yawDeg,pitchDeg` so close-range and far-range rock vistas are
 * deep-linkable and capturable.
 * @param {string} hash
 * @returns {{ x: number, z: number, yaw: number, pitch: number } | null}
 */
export function poseFromHash(hash) {
  const raw = (hash || "").replace(/^#/, "");
  if (!raw) return null;
  const params = new URLSearchParams(raw);
  if (params.has("at")) {
    const parts = params.get("at").split(",").map(Number);
    if (parts.length >= 2 && parts.every(Number.isFinite)) {
      return {
        x: parts[0],
        z: parts[1],
        yaw: parts[2] ?? 0,
        pitch: parts[3] ?? -6,
      };
    }
  }
  const range = params.get("range");
  if (range === "close") {
    return { x: -0.2, z: -3.2, yaw: 6, pitch: -11 };
  }
  if (range === "far") {
    return { x: 0.0, z: 18.0, yaw: 0, pitch: -4 };
  }
  return null;
}
