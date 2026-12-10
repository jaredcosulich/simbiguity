// state.js — URL hash parameters for the Brittle Fracture demo
// (`#preset=drop-bench&height=1.20&floor=oak&paused=1`).

/** Preset numbers for `physics_breakage_preset`, keyed by URL hash name. */
export const PRESET = Object.freeze({
  "glass-stone": 0,
  "glass-carpet": 1,
  "porcelain-heights": 2,
  "window-pane": 3,
  "drop-bench": 4,
});

/** Floor indices for `physics_breakage_set_floor`. */
export const FLOOR = Object.freeze({
  stone: 0,
  oak: 1,
  carpet: 2,
});

/** Default floor key for each preset. */
export function defaultFloorForPreset(preset) {
  if (preset === "glass-carpet") return "carpet";
  if (preset === "porcelain-heights") return "oak";
  return "stone";
}

/**
 * Parses the URL hash (`#preset=glass-stone&height=0.75&floor=stone&paused=1&steps=48`).
 * Unknown presets fall back to `glass-stone`.
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const name = p.get("preset");
  const preset = Object.hasOwn(PRESET, name ?? "") ? name : "glass-stone";
  const floorParam = p.get("floor");
  const floor = Object.hasOwn(FLOOR, floorParam ?? "") ? floorParam : null;
  const hRaw = p.get("height");
  const hNum = hRaw === null ? null : Number(hRaw);
  const height = Number.isFinite(hNum) ? Math.min(2.5, Math.max(0.15, hNum)) : null;
  const stepsRaw = p.get("steps");
  const stepsNum = stepsRaw === null ? null : Number(stepsRaw);
  const steps = Number.isFinite(stepsNum) && stepsNum >= 0 ? Math.round(stepsNum) : null;
  const pausedParam = p.get("paused");
  return {
    preset,
    floor,
    height,
    steps,
    paused: pausedParam === null ? null : pausedParam === "1",
  };
}
