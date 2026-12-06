// readouts.js — the box-drop page's readout text, as pure functions.
//
// Kept apart from the page so the formatting can be tested in node without
// a browser or a .wasm file.

/**
 * The text for the "Simulated time" and "Fixed steps taken" cards.
 *
 * The page steps the world by the same fixed `dt` every frame, so the number
 * of steps taken is simply time ÷ dt. Rounding absorbs the tiny error that
 * adding 1/60 many times builds up in floating point (60 additions of 1/60
 * give 0.9999999999999999, not 1).
 *
 * @param {number} time simulated time in seconds
 * @param {number} dt the fixed step size in seconds
 * @returns {{ time: string, steps: string }}
 */
export function readoutText(time, dt) {
  return { time: `${time.toFixed(2)} s`, steps: String(Math.round(time / dt)) };
}

/**
 * The "Bridges loaded" card: each engine with the browser API version its
 * .wasm reported, such as "physics v1, render v1".
 *
 * @param {Record<string, { bridge: { abiVersion: number } }>} engines
 *   loaded engine APIs, keyed by the name to show
 */
export function bridgesLabel(engines) {
  return Object.entries(engines)
    .map(([name, api]) => `${name} v${api.bridge.abiVersion}`)
    .join(", ");
}
