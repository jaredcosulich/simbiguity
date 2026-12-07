// state.js — the materials demo's page state, read from and written to the
// URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #d=2           the bulb hangs 2 m above the spheres (default 1)
//   #lights=8      eight coloured bulbs instead of one (1..8)
//   #ninth         also ask the decoder to take a ninth light

/** The bulb distances the page offers, metres. */
export const DISTANCES = Object.freeze([1, 2]);

/**
 * @param {string} hash e.g. "#d=2&lights=8"
 * @returns {{ distance: number, lights: number, ninth: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const d = Number(p.get("d"));
  const n = Math.round(Number(p.get("lights")));
  return {
    distance: Number.isFinite(d) && d > 0 && d <= 10 ? d : 1,
    lights: Number.isFinite(n) && n >= 1 && n <= 8 ? n : 1,
    ninth: p.has("ninth"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState({ distance = 1, lights = 1, ninth = false }) {
  const p = [];
  if (distance !== 1) p.push(`d=${distance}`);
  if (lights !== 1) p.push(`lights=${lights}`);
  if (ninth) p.push("ninth");
  return p.length ? `#${p.join("&")}` : "";
}

/** Lux a bulb of `lumens` puts on a surface facing it `metres` away: Φ / 4π / d². */
export function luxAt(lumens, metres) {
  return lumens / (4 * Math.PI) / (metres * metres);
}
