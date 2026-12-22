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

// A frame never asks for more than this much real time (a tab left in the
// background should not jump hours ahead on its return).
export const MAX_FRAME = 0.1;

// Simulated seconds to run for a frame that took `realSeconds`, or null while
// a linked moment (`t=`) is held still until the reader restarts it.
export function frameAdvance(state, realSeconds) {
  if (state.t !== null) return null;
  const clamped = Number.isFinite(realSeconds) ? Math.max(0, Math.min(MAX_FRAME, realSeconds)) : 0;
  return clamped * state.speed;
}

// Pre-running a linked moment goes in slices of simulated time small enough
// for the bridge to step in one call (it caps the steps per call).
export const PRE_RUN_SLICE = 600;

// The slices, in seconds, that add up to a pre-run of `t` seconds:
// e.g. 1500 → [600, 600, 300]. Nothing for a null or zero `t`.
export function preRunSlices(t, slice = PRE_RUN_SLICE) {
  const slices = [];
  for (let left = t ?? 0; left > 0; left -= slice) slices.push(Math.min(slice, left));
  return slices;
}
