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

export const VALID_PRESETS = Object.freeze(["still", "ripples", "drop", "lens"]);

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
    preset: "ripples",
    depth: 1.0,
    sunAltDeg: 75,
    sunAzDeg: 28,
    lensRadius: 0.25,
    playing: true,
  };
}

export function parseHash(hashStr = "") {
  const params = new URLSearchParams(String(hashStr).replace(/^#/, ""));
  const rawPreset = params.get("preset");
  const preset = VALID_PRESETS.includes(rawPreset) ? rawPreset : "ripples";
  const depth = parseFloat(params.get("depth"));
  const sun = parseFloat(params.get("sun"));
  const radius = parseFloat(params.get("radius"));
  const steps = parseInt(params.get("steps"), 10);
  const playParam = params.get("play");
  return {
    preset,
    depth: clampNumber(depth, MIN_DEPTH, MAX_DEPTH, 1.0),
    sun: clampNumber(sun, MIN_SUN_ALT, MAX_SUN_ALT, preset === "lens" ? 90 : 75),
    radius: clampNumber(radius, MIN_LENS_RADIUS, MAX_LENS_RADIUS, 0.25),
    steps: Number.isFinite(steps) && steps >= 0 ? steps : null,
    play: playParam === "0" ? false : playParam === "1" ? true : null,
  };
}

export function serializeHash(state) {
  const params = new URLSearchParams();
  params.set("preset", VALID_PRESETS.includes(state.preset) ? state.preset : "ripples");
  params.set("depth", clampNumber(state.depth, MIN_DEPTH, MAX_DEPTH, 1.0).toFixed(2));
  params.set("sun", String(Math.round(clampNumber(state.sunAltDeg, MIN_SUN_ALT, MAX_SUN_ALT, 75))));
  if (state.preset === "lens") {
    params.set("radius", clampNumber(state.lensRadius, MIN_LENS_RADIUS, MAX_LENS_RADIUS, 0.25).toFixed(2));
  }
  return `#${params.toString()}`;
}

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
