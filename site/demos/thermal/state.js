// The demo's settings, read from and written to the URL hash so any moment
// can be linked to: e.g. #scene=room&speed=1800&t=7200&heater=off.

export const SCENES = Object.freeze(["tea", "room", "lamp", "fin"]);

// How many simulated seconds pass per real second.
export const SPEEDS = Object.freeze([1, 10, 60, 300, 1800]);

// A comfortable default pace per scene: a cup cools in minutes, a room in hours.
export const DEFAULT_SPEED = Object.freeze({ tea: 60, room: 1800, lamp: 10, fin: 10 });

// Cooling-fin defaults and material conductivity presets (W/(m·K)).
export const FIN_DEFAULTS = Object.freeze({ lengthMm: 100, convection: 25, conductivity: 400 });
export const FIN_MATERIALS = Object.freeze([
  Object.freeze({ id: "copper", label: "Copper (k = 400)", k: 400 }),
  Object.freeze({ id: "aluminium", label: "Aluminium (k = 237)", k: 237 }),
  Object.freeze({ id: "steel", label: "Stainless steel (k = 16)", k: 16 }),
]);

// Longest pre-run a link may ask for (two days of simulated time).
const MAX_T = 2 * 24 * 3600;

function clampNumber(raw, min, max, fallback) {
  const n = Number.parseFloat(raw);
  return Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : fallback;
}

function finFromParams(params) {
  const lengthMm = Math.round(clampNumber(params.get("length"), 20, 1000, FIN_DEFAULTS.lengthMm));
  const convection = Math.round(clampNumber(params.get("h"), 5, 100, FIN_DEFAULTS.convection));
  const mat = FIN_MATERIALS.find((m) => m.id === params.get("mat"));
  const conductivity = mat
    ? mat.k
    : Math.round(clampNumber(params.get("k"), 5, 450, FIN_DEFAULTS.conductivity));
  return { lengthMm, convection, conductivity };
}

export function stateFromHash(hash) {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const scene = SCENES.includes(params.get("scene")) ? params.get("scene") : "tea";
  const speedRaw = Number.parseInt(params.get("speed"), 10);
  const speed = SPEEDS.includes(speedRaw) ? speedRaw : DEFAULT_SPEED[scene];
  const tRaw = Number.parseFloat(params.get("t"));
  // `t` holds the scene still after running exactly that many simulated seconds.
  const t = Number.isFinite(tRaw) && tRaw >= 0 ? Math.min(tRaw, MAX_T) : null;
  const base = { scene, speed, heater: params.get("heater") !== "off", t };
  return scene === "fin" ? { ...base, fin: finFromParams(params) } : base;
}

export function hashFromState(state) {
  const parts = [];
  if (state.scene !== "tea") parts.push(`scene=${state.scene}`);
  if (state.speed !== DEFAULT_SPEED[state.scene]) parts.push(`speed=${state.speed}`);
  if (!state.heater) parts.push("heater=off");
  if (state.t !== null) parts.push(`t=${state.t}`);
  if (state.scene === "fin" && state.fin) {
    if (state.fin.lengthMm !== FIN_DEFAULTS.lengthMm) parts.push(`length=${state.fin.lengthMm}`);
    if (state.fin.convection !== FIN_DEFAULTS.convection) parts.push(`h=${state.fin.convection}`);
    if (state.fin.conductivity !== FIN_DEFAULTS.conductivity) parts.push(`k=${state.fin.conductivity}`);
  }
  return parts.length ? `#${parts.join("&")}` : "";
}

// The scene number the WASM bridge expects (`thermal_new`).
export function sceneCode(scene) {
  return SCENES.indexOf(scene);
}

// The speed picker's choices: [{ value, label }], e.g. "60× faster".
export function speedOptions() {
  return SPEEDS.map((s) => ({ value: String(s), label: s === 1 ? "real time" : `${s}× faster` }));
}

// Choosing a scene starts it fresh: its own default speed, heater on, live.
export function chooseScene(state, scene) {
  const next = { scene, speed: DEFAULT_SPEED[scene], heater: true, t: null };
  return scene === "fin" ? { ...next, fin: { ...FIN_DEFAULTS } } : next;
}

// How much time a frame runs and how a linked moment is pre-run are shared
// with the other hash-state demos.
export { MAX_FRAME, frameAdvance, preRunSlices } from "../../js/demo-clock.js";

// Pre-running a linked moment goes in slices of simulated time small enough
// for the bridge to step in one call (it caps the steps per call).
export const PRE_RUN_SLICE = 600;
