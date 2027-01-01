// state.js — the fluids demo's page state, kept in the URL hash so every
// view can be linked to (and captured as a scenario). Pure.

/** The 3D smoke views driven by the stable-fluids solver (or WebGPU compute). */
export const SMOKE_VIEWS = Object.freeze(["candle", "draught", "kettle"]);

/** The views, in tab order. */
export const VIEWS = Object.freeze(["candle", "draught", "kettle", "tank", "fill", "drain", "ripple"]);

/** The liquid views: water with a free surface (3D surface mesh by default, or 2D slice). */
export const POOL_VIEWS = Object.freeze(["fill", "drain", "ripple"]);

/** Whether `view` renders a 3D marching-tetrahedra liquid surface mesh (`Command::ReplaceMesh`). */
export function isSurfaceView(view, slice2d = false) {
  return POOL_VIEWS.includes(view) && !slice2d;
}

/** Whether `view` is drawn as a picture of 2D pixels (the stir tank, or a liquid view in 2D slice mode). */
export function isPixelView(view, slice2d = false) {
  return view === "tank" || (Boolean(slice2d) && POOL_VIEWS.includes(view));
}

/**
 * Whether a page part marked `data-only="…"` shows on `view`. The mark is a
 * space-separated list of the views it belongs to, e.g. "fill drain".
 * @param {string} only the `data-only` value
 * @param {string} view
 */
export function isShownFor(only, view) {
  return String(only).split(" ").includes(view);
}

/**
 * Reads `#view=…&warm=…` into a state. Unknown or missing values fall back
 * to the candle with no warm-up.
 * `warm` is seconds of simulated time to run before the first frame, so a
 * link can open on smoke that is already rising.
 * @param {string} hash
 * `swirl=1` (tank only) sets the tank turning before the warm-up.
 * @returns {{ view: string, warm: number, swirl: boolean }}
 */
export function stateFromHash(hash) {
  const params = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const view = VIEWS.includes(params.get("view")) ? params.get("view") : "candle";
  const warm = Number(params.get("warm"));
  return {
    view,
    warm: Number.isFinite(warm) && warm > 0 ? Math.min(warm, 20) : 0,
    swirl: view === "tank" && params.get("swirl") === "1",
  };
}

/** Valid presets for the 2D tank view. */
export const TANK_PRESETS = Object.freeze(["stir", "cylinder"]);

/** Bounds and default Reynolds number for the Cylinder wake tank preset. */
export const MIN_CYLINDER_RE = 40;
export const MAX_CYLINDER_RE = 150;
export const DEFAULT_CYLINDER_RE = 100;

/**
 * Reads the 2D tank preset (`stir` or `cylinder`) and Reynolds number (`40..=150`)
 * from the URL hash (with query fallback) without changing `stateFromHash`.
 * @param {string} hash
 * @param {string} [search]
 * @returns {{ preset: string, re: number }}
 */
export function tankPresetFromHash(hash, search = "") {
  const hashParams = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const searchParams = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  const get = (key) => hashParams.get(key) ?? searchParams.get(key);
  const rawPreset = get("preset");
  const preset = TANK_PRESETS.includes(rawPreset) ? rawPreset : "stir";
  const rawReStr = get("re");
  const rawRe = rawReStr !== null && rawReStr !== "" ? Number(rawReStr) : NaN;
  const re = Number.isFinite(rawRe)
    ? Math.max(MIN_CYLINDER_RE, Math.min(MAX_CYLINDER_RE, Math.round(rawRe)))
    : DEFAULT_CYLINDER_RE;
  return { preset, re };
}

/** Valid resolution presets for the fluids demo picker. */
export const RESOLUTIONS = Object.freeze(["standard", "fine", "64"]);

/** Valid pressure preconditioner choices for the fluids demo picker. */
export const SOLVERS = Object.freeze(["multigrid", "mic0"]);

/**
 * Reads optional solver/resolution/slice overrides (`res`, `solver`, `debug`, `slice`)
 * from the URL hash (and optional query string fallback) without altering the core
 * `stateFromHash` shape.
 * @param {string} hash
 * @param {string} [search]
 * @returns {{ resolution: string, solver: string, debugBand: boolean, slice2d: boolean }}
 */
export function solverOptionsFromHash(hash, search = "") {
  const hashParams = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const searchParams = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  const get = (key) => hashParams.get(key) ?? searchParams.get(key);
  const res = get("res");
  const solver = get("solver");
  const debugBand = get("debug") === "1";
  const slice2d = debugBand || get("slice") === "2d";
  return {
    resolution: RESOLUTIONS.includes(res) ? res : "standard",
    solver: SOLVERS.includes(solver) ? solver : "multigrid",
    debugBand,
    slice2d,
  };
}

/**
 * Maps `(view, resolution, solver, slice2d)` to the WASM bridge factory options.
 * @param {string} view
 * @param {string} resolution
 * @param {string} solver
 * @param {boolean} [slice2d]
 */
export function buildOptionsFor(view, resolution, solver, slice2d = false) {
  const preconditioner = SOLVERS.includes(solver) ? solver : "multigrid";
  if (POOL_VIEWS.includes(view)) {
    const scale = resolution === "fine" || resolution === "64" ? 2 : 1;
    return slice2d
      ? { scale, preconditioner, narrowBand: 3 }
      : { scale, preconditioner };
  }
  if (view === "tank") {
    const scale = resolution === "fine" || resolution === "64" ? 2 : 1;
    return { scale, preconditioner };
  }
  const nx = resolution === "64" ? 64 : resolution === "fine" ? 48 : 24;
  return { nx, preconditioner };
}

/** The hash for `state` (empty for the default view). */
export function hashFromState(state) {
  const parts = [];
  if (state.view && state.view !== "candle") parts.push(`view=${state.view}`);
  if (state.swirl && state.view === "tank") parts.push("swirl=1");
  if (state.warm > 0) parts.push(`warm=${state.warm}`);
  return parts.length ? `#${parts.join("&")}` : "";
}

/**
 * Updates `currentHash` with the active 2D tank preset (`stir` or `cylinder`)
 * and Reynolds number (`40..=150`), preserving unrelated query/hash params.
 * @param {string} currentHash
 * @param {{ preset: string, re: number }} tankOpts
 */
export function hashWithTankPreset(currentHash, tankOpts) {
  const outParams = new URLSearchParams(String(currentHash || "").replace(/^#/, ""));
  outParams.set("view", "tank");
  if (tankOpts?.preset === "cylinder") {
    outParams.set("preset", "cylinder");
    outParams.set("re", String(tankOpts.re));
    outParams.delete("swirl");
  } else {
    outParams.delete("preset");
    outParams.delete("re");
  }
  const qs = outParams.toString();
  return qs ? `#${qs}` : "";
}

/**
 * Builds the next URL hash when switching tabs/views, preserving `sim`/`res`/`compare`
 * overrides and attaching cylinder-wake params when viewing the 2D tank.
 * @param {string} currentHash
 * @param {{ view: string, warm: number, swirl: boolean }} state
 * @param {{ preset: string, re: number }} tankOpts
 */
export function hashForViewChange(currentHash, state, tankOpts) {
  const prevHash = new URLSearchParams(String(currentHash || "").replace(/^#/, ""));
  const outParams = new URLSearchParams(hashFromState(state).replace(/^#/, ""));
  for (const key of ["sim", "res", "compare"]) {
    const val = prevHash.get(key);
    if (val && !outParams.has(key)) outParams.set(key, val);
  }
  if (state.view === "tank" && tankOpts?.preset === "cylinder") {
    outParams.set("preset", "cylinder");
    outParams.set("re", String(tankOpts.re));
  }
  const qs = outParams.toString();
  return qs ? `#${qs}` : "";
}
