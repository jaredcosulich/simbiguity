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
