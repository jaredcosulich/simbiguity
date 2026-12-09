// state.js — URL hash parameters for the Granular Materials demo
// (`#preset=hourglass&material=dry-sand&moisture=0.35&steps=90&paused=1`).

/** Preset numbers for `physics_granular_preset`, keyed by URL hash name. */
export const PRESET = Object.freeze({
  hourglass: 0,
  "sand-pile": 1,
  "damp-sand": 2,
  "beach-walk": 3,
  "ball-crater": 4,
});

/** Material indices for `physics_granular_set_material`. */
export const MATERIAL = Object.freeze({
  "dry-sand": 0,
  "wet-sand": 1,
  gravel: 2,
  sugar: 3,
  soil: 4,
});

/** Default moisture value for each catalog material. */
export function defaultMoistureForMaterial(mat) {
  if (mat === "wet-sand") return 0.25;
  if (mat === "soil") return 0.15;
  return 0.0;
}

/**
 * Parses the URL hash (`#preset=sand-pile&material=gravel&moisture=0.4&steps=115&paused=1`).
 * Unknown presets fall back to `hourglass`.
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const name = p.get("preset");
  const preset = Object.hasOwn(PRESET, name ?? "") ? name : "hourglass";
  const matParam = p.get("material");
  const material = Object.hasOwn(MATERIAL, matParam ?? "") ? matParam : null;
  const mRaw = p.get("moisture");
  const mNum = mRaw === null ? null : Number(mRaw);
  const moisture = Number.isFinite(mNum) ? Math.min(1.0, Math.max(0.0, mNum)) : null;
  const stepsRaw = p.get("steps");
  const stepsNum = stepsRaw === null ? null : Number(stepsRaw);
  const steps = Number.isFinite(stepsNum) && stepsNum >= 0 ? Math.round(stepsNum) : null;
  const pausedParam = p.get("paused");
  return {
    preset,
    material,
    moisture,
    steps,
    paused: pausedParam === null ? null : pausedParam === "1",
  };
}
