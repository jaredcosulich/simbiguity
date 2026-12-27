// state.js — what the Mechanisms page's URL hash asks for: which moment
// to open on (a preset) and whether time runs. Links and screenshots use
// it, e.g. `#preset=door-closing&paused=1`.

/** Preset numbers for `physics_mech_preset`, by their names in the URL hash. */
export const PRESET = Object.freeze({
  start: 0,
  "door-closing": 1,
  "locked-pushed": 2,
  unlocked: 3,
  "drawer-out": 4,
  "lamp-swinging": 5,
  atwood: 6,
  "sash-raised": 7,
  "sash-broken": 8,
  "block-and-tackle": 9,
  "gears-turning": 10,
  "ratchet-held": 11,
  "wrong-key-stopped": 12,
  "clock-ticking": 13,
  "ratchet-released": 14,
  "right-key-open": 15,
});

/**
 * What the URL hash asks for: `#preset=door-closing&paused=1`. An unknown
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
