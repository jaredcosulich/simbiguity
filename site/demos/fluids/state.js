// state.js — the fluids demo's page state, kept in the URL hash so every
// view can be linked to (and captured as a scenario). Pure.

/** The views, in tab order. */
export const VIEWS = Object.freeze(["candle", "draught", "kettle", "tank"]);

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

/** The hash for `state` (empty for the default view). */
export function hashFromState(state) {
  const parts = [];
  if (state.view && state.view !== "candle") parts.push(`view=${state.view}`);
  if (state.swirl && state.view === "tank") parts.push("swirl=1");
  if (state.warm > 0) parts.push(`warm=${state.warm}`);
  return parts.length ? `#${parts.join("&")}` : "";
}
