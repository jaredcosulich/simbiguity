// The demo's settings, read from and written to the URL hash so any moment
// can be linked to: e.g. #scene=room&speed=1800&t=7200&heater=off.

export const SCENES = Object.freeze(["tea", "room", "lamp"]);

// How many simulated seconds pass per real second.
export const SPEEDS = Object.freeze([1, 10, 60, 300, 1800]);

// A comfortable default pace per scene: a cup cools in minutes, a room in hours.
export const DEFAULT_SPEED = Object.freeze({ tea: 60, room: 1800, lamp: 10 });

// Longest pre-run a link may ask for (two days of simulated time).
const MAX_T = 2 * 24 * 3600;

export function stateFromHash(hash) {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const scene = SCENES.includes(params.get("scene")) ? params.get("scene") : "tea";
  const speedRaw = Number.parseInt(params.get("speed"), 10);
  const speed = SPEEDS.includes(speedRaw) ? speedRaw : DEFAULT_SPEED[scene];
  const tRaw = Number.parseFloat(params.get("t"));
  // `t` holds the scene still after running exactly that many simulated seconds.
  const t = Number.isFinite(tRaw) && tRaw >= 0 ? Math.min(tRaw, MAX_T) : null;
  return { scene, speed, heater: params.get("heater") !== "off", t };
}

export function hashFromState(state) {
  const parts = [];
  if (state.scene !== "tea") parts.push(`scene=${state.scene}`);
  if (state.speed !== DEFAULT_SPEED[state.scene]) parts.push(`speed=${state.speed}`);
  if (!state.heater) parts.push("heater=off");
  if (state.t !== null) parts.push(`t=${state.t}`);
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
  return { ...state, scene, speed: DEFAULT_SPEED[scene], heater: true, t: null };
}

// How much time a frame runs and how a linked moment is pre-run are shared
// with the other hash-state demos.
export { MAX_FRAME, frameAdvance, preRunSlices } from "../../js/demo-clock.js";

// Pre-running a linked moment goes in slices of simulated time small enough
// for the bridge to step in one call (it caps the steps per call).
export const PRE_RUN_SLICE = 600;
