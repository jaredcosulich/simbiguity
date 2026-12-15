// state.js — URL hash parsing, serialization, and preset copy for the Polar Aurora demo.

export const PRESET_INFO = Object.freeze({
  quiet: {
    code: 0,
    title: "Quiet Green Arc (Kp 2) — mirror-calm arctic fjord",
    blurb:
      "Moderate ~2.4 keV electrons deposit energy near 115 km, exciting luminous 557.7 nm atomic oxygen green curtains with a delicate high-altitude 630.0 nm crimson top edge mirrored in calm icy fjord water.",
    caption:
      "Drag to orbit the nocturnal fjord, scroll to zoom. Adjust Kp to expand the auroral oval or raise E₀ to drive electrons deeper into molecular nitrogen.",
    defaultKp: 2.0,
    defaultE0: 2.4,
  },
  substorm: {
    code: 1,
    title: "Geomagnetic Substorm Corona (Kp 7) — folding curtains & violet fringes",
    blurb:
      "Energetic ~10.5 keV substorm electrons plunge below 100 km, exciting vivid 427.8 nm N₂⁺ violet-magenta lower borders beneath blazing 557.7 nm green cores folded by Kelvin-Helmholtz velocity shear.",
    caption:
      "Notice the 427.8 nm violet lower fringe appearing below 105 km and the intense green-violet shimmer reflecting across the icy fjord.",
    defaultKp: 7.0,
    defaultE0: 10.5,
  },
  sar: {
    code: 2,
    title: "High-Altitude Red SAR Arc (Low E₀) — unquenched 630.0 nm crimson",
    blurb:
      "Soft ~0.45 keV electrons stop high in the upper thermosphere above 180 km where N₂ density is low enough that forbidden O(¹D) atoms radiate crimson 630.0 nm light before colliding.",
    caption:
      "Collisional quenching suppresses 630.0 nm below ~180 km; soft electrons deposit above the quenching layer, turning the arctic sky ruby red.",
    defaultKp: 4.5,
    defaultE0: 0.45,
  },
  dipole: {
    code: 3,
    title: "Dipole Magnetic Bottle — 3D field lines, mirror bounce & loss cone",
    blurb:
      "Live symplectic Boris integration in Earth's magnetic dipole: emerald trapped electrons (α_eq > α_lc) spiral and mirror between hemispheres conserving kinetic energy and μ, while magenta loss-cone electrons (α_eq < α_lc) precipitate into the glowing polar ovals.",
    caption:
      "Drag to inspect Earth's L = 3.5, 4.8, and 6.2 dipole shells. Raise Kp to expand the polar auroral oval equatorward.",
    defaultKp: 4.0,
    defaultE0: 5.0,
  },
});

const VALID_PRESETS = Object.keys(PRESET_INFO);

function parseNum(v, fallback, min, max) {
  if (v === null || v === undefined || v === "") return fallback;
  const n = Number(v);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

function parseCam(raw) {
  if (!raw) return null;
  const parts = raw.split(",").map(Number);
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return null;
  return parts;
}

/** Parses URL hash `#preset=quiet&kp=2&e0=2.4&t=0&still=1&cam=yaw,pitch,dist`. */
export function stateFromHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const rawPreset = params.get("preset") || params.get("scene") || "quiet";
  const preset = VALID_PRESETS.includes(rawPreset) ? rawPreset : "quiet";
  const info = PRESET_INFO[preset];
  const kp = parseNum(params.get("kp"), info.defaultKp, 0.0, 9.0);
  const e0 = parseNum(params.get("e0"), info.defaultE0, 0.3, 15.0);
  const t = parseNum(params.get("t"), 0.0, 0.0, 60.0);
  const still = params.get("still") === "1" || params.get("play") === "0";
  const cam = parseCam(params.get("cam"));
  return { preset, kp, e0, t, still, cam };
}

/** Serializes interactive state back into a compact URL hash. */
export function hashFromState(state) {
  const parts = [`preset=${state.preset}`];
  const info = PRESET_INFO[state.preset] || PRESET_INFO.quiet;
  if (Math.abs(state.kp - info.defaultKp) > 0.05) parts.push(`kp=${state.kp.toFixed(1)}`);
  if (Math.abs(state.e0 - info.defaultE0) > 0.05) parts.push(`e0=${state.e0.toFixed(2)}`);
  if (state.still) parts.push("still=1");
  return `#${parts.join("&")}`;
}
