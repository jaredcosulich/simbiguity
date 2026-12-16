// URL hash parsing and serialization for the Earthquakes 3D demo.

export const SCENES = Object.freeze(["town", "ofc", "triangulate", "block", "waves"]);

export const DEFAULT_STATE = Object.freeze({
  scene: "town",
  blocks: 1,
  speed: 0.28,
  alpha: 0.22,
  magnitude: 6.0,
  timeScale: 0.40,
  visualGain: 12,
  cameraView: "near",
  tool: "trigger",
  seed: 42,
  steps: 0,
  epiX: 18,
  epiY: -12,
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

  const blocks = Math.round(parseFinite(params.get("blocks"), DEFAULT_STATE.blocks, 1, 16));
  const defaultSpeed = blocks > 1 ? 0.18 : DEFAULT_STATE.speed;
  const defaultMag = scene === "waves" ? 6.5 : DEFAULT_STATE.magnitude;
  const steps = Math.round(parseFinite(params.get("steps"), 0, 0, 2000));
  const playParam = params.get("play");
  const play = playParam === null ? steps === 0 : playParam !== "0" && playParam !== "false";
  const rawCam = params.get("cam");
  const cameraView = rawCam === "far" ? "far" : "near";
  const rawTool = params.get("tool");
  const tool = rawTool === "station" ? "station" : "trigger";

  return {
    scene,
    blocks,
    speed: parseFinite(params.get("speed"), defaultSpeed, 0.0, 1.0),
    alpha: parseFinite(params.get("alpha"), DEFAULT_STATE.alpha, 0.12, 0.24),
    magnitude: parseFinite(params.get("mag"), defaultMag, 4.0, 8.0),
    timeScale: parseFinite(params.get("slow"), DEFAULT_STATE.timeScale, 0.05, 1.0),
    visualGain: Math.round(parseFinite(params.get("gain"), DEFAULT_STATE.visualGain, 1, 30)),
    cameraView,
    tool,
    seed: Math.round(parseFinite(params.get("seed"), DEFAULT_STATE.seed, 1, 99999)),
    steps,
    epiX: parseFinite(params.get("ex"), DEFAULT_STATE.epiX, -85, 85),
    epiY: parseFinite(params.get("ey"), DEFAULT_STATE.epiY, -85, 85),
    play,
  };
}

export function hashFromState(state) {
  const params = new URLSearchParams();
  params.set("scene", state.scene);
  if (state.scene === "block") {
    params.set("blocks", String(state.blocks));
    params.set("speed", state.speed.toFixed(2));
  } else if (state.scene === "ofc") {
    params.set("alpha", state.alpha.toFixed(2));
  } else if (state.scene === "triangulate") {
    params.set("mag", state.magnitude.toFixed(1));
    params.set("ex", String(Math.round(state.epiX)));
    params.set("ey", String(Math.round(state.epiY)));
  } else if (state.scene === "waves" || state.scene === "town") {
    params.set("mag", state.magnitude.toFixed(1));
    if (state.cameraView === "far") params.set("cam", "far");
  }
  if (state.timeScale !== DEFAULT_STATE.timeScale && Number.isFinite(state.timeScale)) {
    params.set("slow", state.timeScale.toFixed(2));
  }
  if (state.visualGain !== DEFAULT_STATE.visualGain && Number.isFinite(state.visualGain)) {
    params.set("gain", String(Math.round(state.visualGain)));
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
