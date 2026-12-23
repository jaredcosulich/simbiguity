// The flames demo's settings, read from and written to the URL hash so any
// moment can be linked to: e.g. #scene=door&door=open&t=5.

// How much time a frame runs and how a linked moment is pre-run are the
// same for every hash-state demo.
export { MAX_FRAME, frameAdvance, preRunSlices } from "../../js/demo-clock.js";

export const SCENES = Object.freeze(["evening", "door", "lamp"]);

// How many simulated seconds pass per real second, and their labels.
export const SPEEDS = Object.freeze([
  { value: 0.1, label: "slow motion (a tenth)" },
  { value: 1, label: "real time" },
  { value: 60, label: "a minute a second" },
  { value: 600, label: "10 minutes a second" },
  { value: 1800, label: "half an hour a second" },
]);

// A comfortable default pace per scene: an evening in a few seconds, the
// flicker at its own speed.
export const DEFAULT_SPEED = Object.freeze({ evening: 1800, door: 1, lamp: 1 });

// The lamp's wick when the page opens, and the choices for it.
export const DEFAULT_WICK = 0.6;
export const WICKS = Object.freeze([0.2, 0.4, 0.6, 0.8, 1]);

// The wick picker's choices as percentages: [{ value: 0.2, label: "20 %" }, …].
export function wickOptions() {
  return WICKS.map((v) => ({ value: v, label: `${Math.round(v * 100)} %` }));
}

// Longest pre-run a link may ask for (a whole evening).
const MAX_T = 8 * 3600;

const SPEED_VALUES = SPEEDS.map((s) => s.value);

function parseLens(raw) {
  if (!raw) return null;
  const parts = String(raw).split(",");
  if (parts.length !== 2) return null;
  const focal35mm = Number.parseFloat(parts[0]);
  const ev100 = Number.parseFloat(parts[1]);
  if (!Number.isFinite(focal35mm) || focal35mm <= 0 || !Number.isFinite(ev100)) return null;
  return { focal35mm, ev100 };
}

function formatLens(lens) {
  if (!lens || !Number.isFinite(lens.focal35mm) || lens.focal35mm <= 0 || !Number.isFinite(lens.ev100)) {
    return null;
  }
  return `lens=${Number(lens.focal35mm.toFixed(2))},${Number(lens.ev100.toFixed(2))}`;
}

export function stateFromHash(hash) {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const scene = SCENES.includes(params.get("scene")) ? params.get("scene") : "evening";
  const speedRaw = Number.parseFloat(params.get("speed"));
  const speed = SPEED_VALUES.includes(speedRaw) ? speedRaw : DEFAULT_SPEED[scene];
  const wickRaw = Number.parseFloat(params.get("wick"));
  const wick = WICKS.includes(wickRaw) ? wickRaw : DEFAULT_WICK;
  const tRaw = Number.parseFloat(params.get("t"));
  // `t` holds the scene still after running exactly that many simulated seconds.
  const t = Number.isFinite(tRaw) && tRaw >= 0 ? Math.min(tRaw, MAX_T) : null;
  const lens = parseLens(params.get("lens"));
  const out = { scene, speed, door: params.get("door") === "open", wick, t };
  if (lens) out.lens = lens;
  return out;
}

export function hashFromState(state) {
  const parts = [];
  if (state.scene !== "evening") parts.push(`scene=${state.scene}`);
  if (state.speed !== DEFAULT_SPEED[state.scene]) parts.push(`speed=${state.speed}`);
  if (state.door) parts.push("door=open");
  if (state.wick !== DEFAULT_WICK) parts.push(`wick=${state.wick}`);
  if (state.t !== null) parts.push(`t=${state.t}`);
  const lensToken = formatLens(state.lens);
  if (lensToken) parts.push(lensToken);
  return parts.length ? `#${parts.join("&")}` : "";
}

// The scene number the WASM bridge expects (`chemistry_flame_new`).
export function sceneCode(scene) {
  return SCENES.indexOf(scene);
}

// Choosing a scene starts it fresh: its own default speed, door shut,
// default wick, live.
export function chooseScene(state, scene) {
  return { ...state, scene, speed: DEFAULT_SPEED[scene], door: false, wick: DEFAULT_WICK, t: null };
}

// Pre-run slices small enough for the bridge to step in one call (it caps
// the steps per call): an hour of the evening's one-second steps, or ten
// seconds of the others' 5 ms steps.
export function preRunSlice(scene) {
  return scene === "evening" ? 3600 : 10;
}
