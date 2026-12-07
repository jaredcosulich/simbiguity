// state.js — what the Hands page's URL hash asks for: which moment to
// open on (a preset) and whether time runs. Links and screenshots use it,
// e.g. `#preset=box-tilted&paused=1`.

/** Preset numbers for `physics_hands_preset`, by their names in the URL hash. */
export const PRESET = Object.freeze({
  start: 0,
  "book-lifted": 1,
  "box-tilted": 2,
  "wardrobe-too-heavy": 3,
  "wardrobe-dragged": 4,
  "door-against-stop": 5,
  "door-pushed-open": 6,
  "drawer-out": 7,
  "pin-in-keyhole": 8,
});

/**
 * What the URL hash asks for: `#preset=box-tilted&paused=1`. An unknown
 * preset falls back to `start`.
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const name = p.get("preset");
  return {
    preset: Object.hasOwn(PRESET, name ?? "") ? name : "start",
    paused: p.get("paused") === "1",
  };
}
