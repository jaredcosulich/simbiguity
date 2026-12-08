// state.js — URL hash parameters for the Soft Bodies demo (`#preset=wire&paused=1`).

/** Preset numbers for `physics_softbody_preset`, keyed by URL hash name. */
export const PRESET = Object.freeze({
  ball: 0,
  "ball-impact": 1,
  cushion: 2,
  "cushion-recover": 3,
  wire: 4,
  shelf: 5,
});

/**
 * Parses the URL hash (`#preset=ball-impact&paused=1`). Unknown presets fall
 * back to `ball`.
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const name = p.get("preset");
  const preset = Object.hasOwn(PRESET, name ?? "") ? name : "ball";
  const pausedParam = p.get("paused");
  return {
    preset,
    paused: pausedParam === null ? null : pausedParam === "1",
  };
}

/**
 * Returns whether `preset` starts paused on a frozen showcase moment when the
 * URL hash does not explicitly pass `paused=0` or `paused=1`.
 */
export function defaultPausedForPreset(preset) {
  return (
    preset === "ball-impact" ||
    preset === "cushion" ||
    preset === "wire" ||
    preset === "shelf"
  );
}
