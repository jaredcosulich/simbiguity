// The demo's settings, read from and written to the URL hash so any moment
// can be linked to: e.g. #scene=painting&speed=3155760&t=946728000.

export const SCENES = Object.freeze(["letter", "painting", "radium"]);

const YEAR = 365.25 * 86400;

// How many simulated seconds pass per real second, and their labels.
export const SPEEDS = Object.freeze([
  { value: 1, label: "real time" },
  { value: 10, label: "10× faster" },
  { value: 60, label: "a minute a second" },
  { value: 600, label: "10 minutes a second" },
  { value: YEAR / 10, label: "a tenth of a year a second" },
  { value: YEAR, label: "a year a second" },
  { value: 5 * YEAR, label: "5 years a second" },
]);

// A comfortable default pace per scene: a letter browns in minutes, a
// painting fades over decades.
export const DEFAULT_SPEED = Object.freeze({ letter: 60, painting: YEAR, radium: 5 * YEAR });

// Longest pre-run a link may ask for (two centuries of simulated time).
const MAX_T = 200 * YEAR;

const SPEED_VALUES = SPEEDS.map((s) => s.value);

export function stateFromHash(hash) {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const scene = SCENES.includes(params.get("scene")) ? params.get("scene") : "letter";
  const speedRaw = Number.parseFloat(params.get("speed"));
  const speed = SPEED_VALUES.includes(speedRaw) ? speedRaw : DEFAULT_SPEED[scene];
  const tRaw = Number.parseFloat(params.get("t"));
  // `t` holds the scene still after running exactly that many simulated seconds.
  const t = Number.isFinite(tRaw) && tRaw >= 0 ? Math.min(tRaw, MAX_T) : null;
  return { scene, speed, lamp: params.get("lamp") !== "off", t };
}

export function hashFromState(state) {
  const parts = [];
  if (state.scene !== "letter") parts.push(`scene=${state.scene}`);
  if (state.speed !== DEFAULT_SPEED[state.scene]) parts.push(`speed=${state.speed}`);
  if (!state.lamp) parts.push("lamp=off");
  if (state.t !== null) parts.push(`t=${state.t}`);
  return parts.length ? `#${parts.join("&")}` : "";
}

// The scene number the WASM bridge expects (`chemistry_new`).
export function sceneCode(scene) {
  return SCENES.indexOf(scene);
}

// The speed picker's choices: [{ value, label }].
export function speedOptions() {
  return SPEEDS.map((s) => ({ value: String(s.value), label: s.label }));
}

// Choosing a scene starts it fresh: its own default speed, lamp on, live.
export function chooseScene(state, scene) {
  return { ...state, scene, speed: DEFAULT_SPEED[scene], lamp: true, t: null };
}

// A frame never asks for more than this much real time (a tab left in the
// background should not jump decades ahead on its return).
export const MAX_FRAME = 0.1;

// Simulated seconds to run for a frame that took `realSeconds`, or null while
// a linked moment (`t=`) is held still until the reader restarts it.
export function frameAdvance(state, realSeconds) {
  if (state.t !== null) return null;
  return Math.min(MAX_FRAME, realSeconds) * state.speed;
}

// Pre-running a linked moment goes in slices small enough for the bridge to
// step in one call (it caps the steps per call): an hour of the letter's
// one-second steps, or ten years of the others' weekly steps.
export function preRunSlice(scene) {
  return scene === "letter" ? 3600 : 10 * YEAR;
}

// The slices, in seconds, that add up to a pre-run of `t` seconds:
// e.g. 9000 in 3600 s slices → [3600, 3600, 1800]. Nothing for a null or zero `t`.
export function preRunSlices(t, slice) {
  const slices = [];
  for (let left = t ?? 0; left > 0; left -= slice) slices.push(Math.min(slice, left));
  return slices;
}
