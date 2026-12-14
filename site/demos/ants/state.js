// URL hash parsing and serialization for the Ant Foraging & Slime-Mould demo.

export const SCENES = Object.freeze(["double-bridge", "foraging", "slime-mould", "maze"]);

export const DEFAULT_STATE = Object.freeze({
  scene: "double-bridge",
  ratio: 2.0,
  evap: 0.015,
  sensor: 5.0,
  mu: 1.0,
  seed: 42,
  steps: 0,
  moveFood: false,
  play: true,
});

function parseFinite(raw, fallback, min, max) {
  if (raw === null || raw === undefined || raw === "") return fallback;
  const n = Number(raw);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

export function stateFromHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const rawScene = params.get("scene");
  const scene = SCENES.includes(rawScene) ? rawScene : DEFAULT_STATE.scene;
  const defaultEvap = scene === "slime-mould" ? 0.055 : 0.015;
  const defaultSensor = scene === "slime-mould" ? 6.0 : DEFAULT_STATE.sensor;
  const steps = Math.round(parseFinite(params.get("steps"), 0, 0, 1500));
  const playParam = params.get("play");
  const play = playParam === null ? steps === 0 : playParam !== "0" && playParam !== "false";

  return {
    scene,
    ratio: parseFinite(params.get("ratio"), DEFAULT_STATE.ratio, 1.2, 2.5),
    evap: parseFinite(params.get("evap"), defaultEvap, 0.002, 0.25),
    sensor: parseFinite(params.get("sensor"), defaultSensor, 2.5, 10.0),
    mu: parseFinite(params.get("mu"), DEFAULT_STATE.mu, 0.5, 2.0),
    seed: Math.round(parseFinite(params.get("seed"), DEFAULT_STATE.seed, 1, 99999)),
    steps,
    moveFood: params.get("moveFood") === "1" || params.get("moveFood") === "true",
    play,
  };
}

export function hashFromState(state) {
  const params = new URLSearchParams();
  params.set("scene", state.scene);
  if (state.scene === "double-bridge") {
    params.set("ratio", state.ratio.toFixed(1));
    params.set("evap", state.evap.toFixed(3));
  } else if (state.scene === "foraging") {
    params.set("evap", state.evap.toFixed(3));
    if (state.moveFood) params.set("moveFood", "1");
  } else if (state.scene === "slime-mould") {
    params.set("evap", state.evap.toFixed(3));
    params.set("sensor", state.sensor.toFixed(1));
  } else if (state.scene === "maze") {
    params.set("mu", state.mu.toFixed(1));
  }
  if (state.seed !== DEFAULT_STATE.seed) {
    params.set("seed", String(state.seed));
  }
  if (state.steps > 0) {
    params.set("steps", String(state.steps));
  }
  if (!state.play) {
    params.set("play", "0");
  }
  return `#${params.toString()}`;
}
