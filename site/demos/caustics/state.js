export const NX = 128;
export const NY = 128;
export const CELL_SIZE = 0.015; // 1.5 cm cells -> 1.905 m x 1.905 m pool
export const POOL_SPAN = (NX - 1) * CELL_SIZE;
export const N_WATER = 1.333;

export const MIN_DEPTH = 0.25;
export const MAX_DEPTH = 2.5;
export const MIN_SUN_ALT = 20;
export const MAX_SUN_ALT = 90;
export const MIN_LENS_RADIUS = 0.15;
export const MAX_LENS_RADIUS = 0.45;
export const MIN_DISPERSION = 0.0;
export const MAX_DISPERSION = 3.0;

export const VALID_PRESETS = Object.freeze(["still", "ripples", "drop", "lens"]);
export const VALID_BASINS = Object.freeze(["pool", "creek"]);
export const VALID_MODES = Object.freeze(["poke", "orbit"]);

export const DEFAULT_CAMERA = Object.freeze({
  yaw: 0.58,
  pitch: 0.72,
  dist: 2.68,
});

export const PRESET_SUMMARIES = Object.freeze({
  still:
    "Still pool: flat water bends every ray identically, lighting the tiled floor uniformly at 1.00× flat irradiance.",
  ripples:
    "Gentle ripples: overlapping wave crests act as moving lenses, weaving a soft dancing net of caustics across the floor.",
  drop:
    "Single drop: a circular crest launched from the center focuses sunlight into a bright ring expanding outward.",
  lens:
    "Single-bump water lens: a spherical cap of radius R = 0.25 m focuses parallel sunlight right at f = nR/(n−1) = 1.00 m and blurs beyond it.",
});

export function clampNumber(value, min, max, fallback) {
  return Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback;
}

export function createInitialState() {
  return {
    basin: "pool",
    preset: "ripples",
    depth: 1.0,
    sunAltDeg: 75,
    sunAzDeg: 28,
    dispersion: 1.0,
    lensRadius: 0.25,
    playing: true,
    mode: "poke",
    yaw: DEFAULT_CAMERA.yaw,
    pitch: DEFAULT_CAMERA.pitch,
    dist: DEFAULT_CAMERA.dist,
  };
}

function parseLensParam(raw) {
  if (!raw) return null;
  const parts = String(raw).split(",");
  if (parts.length !== 2) return null;
  const focal35mm = Number.parseFloat(parts[0]);
  const ev100 = Number.parseFloat(parts[1]);
  if (!Number.isFinite(focal35mm) || focal35mm <= 0 || !Number.isFinite(ev100)) return null;
  return { focal35mm, ev100 };
}

export function parseHash(hashStr = "") {
  const params = new URLSearchParams(String(hashStr).replace(/^#/, ""));
  const rawBasin = params.get("basin");
  const basin = VALID_BASINS.includes(rawBasin) ? rawBasin : "pool";
  const rawPreset = params.get("preset");
  const preset = VALID_PRESETS.includes(rawPreset) ? rawPreset : "ripples";
  const rawMode = params.get("mode");
  const mode = VALID_MODES.includes(rawMode) ? rawMode : "poke";
  const depth = parseFloat(params.get("depth"));
  const sun = parseFloat(params.get("sun"));
  const az = parseFloat(params.get("az"));
  const dispersion = parseFloat(params.get("dispersion"));
  const radius = parseFloat(params.get("radius"));
  const camParts = (params.get("cam") || "").split(",").map(Number.parseFloat);
  const hasCam = camParts.length === 3 && camParts.every(Number.isFinite);
  const yaw = hasCam ? camParts[0] : parseFloat(params.get("yaw"));
  const pitch = hasCam ? camParts[1] : parseFloat(params.get("pitch"));
  const dist = hasCam ? camParts[2] : parseFloat(params.get("dist"));
  const steps = parseInt(params.get("steps"), 10);
  const playParam = params.get("play");
  const stillParam = params.get("still");
  const lens = parseLensParam(params.get("lens"));
  const out = {
    basin,
    preset,
    mode,
    depth: clampNumber(depth, MIN_DEPTH, MAX_DEPTH, 1.0),
    sun: clampNumber(sun, MIN_SUN_ALT, MAX_SUN_ALT, preset === "lens" ? 90 : 75),
    az: clampNumber(az, -180, 180, 28),
    dispersion: clampNumber(dispersion, MIN_DISPERSION, MAX_DISPERSION, 1.0),
    radius: clampNumber(radius, MIN_LENS_RADIUS, MAX_LENS_RADIUS, 0.25),
    yaw: Number.isFinite(yaw) ? yaw : DEFAULT_CAMERA.yaw,
    pitch: clampNumber(pitch, 0.14, 1.48, DEFAULT_CAMERA.pitch),
    dist: clampNumber(dist, 1.35, 7.5, DEFAULT_CAMERA.dist),
    steps: Number.isFinite(steps) && steps >= 0 ? steps : null,
    play: stillParam === "1" ? false : playParam === "0" ? false : playParam === "1" ? true : null,
  };
  if (lens) out.lens = lens;
  return out;
}

export function serializeHash(state) {
  const parts = [];
  if (state.basin && VALID_BASINS.includes(state.basin) && state.basin !== "pool") {
    parts.push(`basin=${state.basin}`);
  }
  parts.push(`preset=${VALID_PRESETS.includes(state.preset) ? state.preset : "ripples"}`);
  parts.push(`depth=${clampNumber(state.depth, MIN_DEPTH, MAX_DEPTH, 1.0).toFixed(2)}`);
  parts.push(`sun=${Math.round(clampNumber(state.sunAltDeg ?? state.sun, MIN_SUN_ALT, MAX_SUN_ALT, 75))}`);
  if (Number.isFinite(state.dispersion) && Math.abs(state.dispersion - 1.0) > 0.01) {
    parts.push(`dispersion=${clampNumber(state.dispersion, MIN_DISPERSION, MAX_DISPERSION, 1.0).toFixed(1)}`);
  }
  if (state.preset === "lens") {
    parts.push(`radius=${clampNumber(state.lensRadius ?? state.radius, MIN_LENS_RADIUS, MAX_LENS_RADIUS, 0.25).toFixed(2)}`);
  }
  if (
    state.lens &&
    Number.isFinite(state.lens.focal35mm) &&
    state.lens.focal35mm > 0 &&
    Number.isFinite(state.lens.ev100)
  ) {
    parts.push(`lens=${Number(state.lens.focal35mm.toFixed(2))},${Number(state.lens.ev100.toFixed(2))}`);
  }
  return `#${parts.join("&")}`;
}

export { parseHash as stateFromHash, serializeHash as hashFromState };

export function lensApertureForRadius(radius, poolSpan = POOL_SPAN) {
  return Math.min(radius * 0.38, poolSpan * 0.32);
}

export function pointerToPoolCoords(clientX, clientY, rect, poolSpan = POOL_SPAN) {
  if (!rect || rect.width <= 0 || rect.height <= 0) {
    return { x: poolSpan * 0.5, y: poolSpan * 0.5 };
  }
  const u = Math.min(0.95, Math.max(0.05, (clientX - rect.left) / rect.width));
  const v = Math.min(0.95, Math.max(0.05, (clientY - rect.top) / rect.height));
  return { x: u * poolSpan, y: v * poolSpan };
}

export function applyPresetState(state, preset, { fixedSteps = null, explicitPlay = null } = {}) {
  if (!VALID_PRESETS.includes(preset)) return { ...state };
  const isDynamic = preset === "ripples" || preset === "drop";
  const playing = isDynamic ? (explicitPlay ?? fixedSteps === null) : false;
  return {
    ...state,
    preset,
    playing,
  };
}
