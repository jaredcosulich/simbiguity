// state.js — URL-hash state and physical formatting helpers for the Shared
// Material Catalog page. Pure functions so they can be unit-tested without DOM.

export const SCENES = Object.freeze(["catalog", "compare", "floor"]);

export const FILTERS = Object.freeze(["all", "wood", "stone", "metal", "cloth", "fluid"]);

export const FINISHES = Object.freeze(["raw", "polished", "worn", "varnished"]);

export const DEFAULT_COMPARE = Object.freeze(["oak", "marble", "wool-carpet"]);

export const FLOOR_CANDIDATES = Object.freeze([
  "oak",
  "slate",
  "marble",
  "brick",
  "concrete",
  "granite",
  "walnut",
  "pine",
]);

export const OCTAVE_BANDS_HZ = Object.freeze([125, 250, 500, 1000, 2000, 4000]);

export const DEFAULT_STATE = Object.freeze({
  scene: "catalog",
  filter: "all",
  compare: DEFAULT_COMPARE,
  floor: "oak",
  finish: "raw",
  wetness: 100,
});

function clampInt(text, lo, hi, fallback) {
  const n = Number(text);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(hi, Math.max(lo, Math.round(n)));
}

/** Parses `#scene=compare&compare=oak,marble,wool-carpet&floor=oak&finish=raw&wetness=100`. */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash || "").replace(/^#/, ""));
  const scene = SCENES.includes(p.get("scene")) ? p.get("scene") : DEFAULT_STATE.scene;
  const filter = FILTERS.includes(p.get("filter")) ? p.get("filter") : DEFAULT_STATE.filter;
  const finish = FINISHES.includes(p.get("finish")) ? p.get("finish") : DEFAULT_STATE.finish;
  const rawCompare = p.get("compare");
  const parsedCompare = rawCompare
    ? rawCompare.split(",").map((s) => s.trim()).filter(Boolean)
    : [];
  const compare = parsedCompare.length === 3 ? parsedCompare : [...DEFAULT_COMPARE];
  const floor = p.get("floor") ? p.get("floor").trim() : DEFAULT_STATE.floor;
  const wetness = p.has("wetness")
    ? clampInt(p.get("wetness"), 0, 100, DEFAULT_STATE.wetness)
    : DEFAULT_STATE.wetness;
  return { scene, filter, compare, floor: floor || DEFAULT_STATE.floor, finish, wetness };
}

/** Encodes `state` back to a minimal URL hash, omitting defaults. */
export function hashFromState(state) {
  const p = new URLSearchParams();
  if (state.scene !== DEFAULT_STATE.scene) p.set("scene", state.scene);
  if (state.filter !== DEFAULT_STATE.filter) p.set("filter", state.filter);
  if (state.compare.join(",") !== DEFAULT_COMPARE.join(",")) {
    p.set("compare", state.compare.join(","));
  }
  if (state.floor !== DEFAULT_STATE.floor) p.set("floor", state.floor);
  if (state.finish !== DEFAULT_STATE.finish) p.set("finish", state.finish);
  if (state.wetness !== DEFAULT_STATE.wetness) p.set("wetness", String(state.wetness));
  const s = p.toString();
  return s ? `#${s}` : "";
}

/** Converts one linear RGB channel in `[0, 1]` to sRGB `0..255`. */
export function linearChannelToSrgbByte(c) {
  const clamped = Math.min(1, Math.max(0, Number(c) || 0));
  const s = clamped <= 0.0031308
    ? 12.92 * clamped
    : 1.055 * Math.pow(clamped, 1 / 2.4) - 0.055;
  return Math.round(Math.min(1, Math.max(0, s)) * 255);
}

/** Converts linear RGB `[r, g, b]` to `#rrggbb` sRGB hex. */
export function linearRgbToHex(rgb) {
  if (!Array.isArray(rgb) || rgb.length < 3) return "#dce4ec";
  const hex = (n) => n.toString(16).padStart(2, "0");
  return `#${hex(linearChannelToSrgbByte(rgb[0]))}${hex(linearChannelToSrgbByte(rgb[1]))}${hex(linearChannelToSrgbByte(rgb[2]))}`;
}

/** Relative Rec.709 linear luminance of `[r, g, b]`. */
export function linearLuminance(rgb) {
  if (!Array.isArray(rgb) || rgb.length < 3) return 0.5;
  return 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
}

/** Normal-incidence Fresnel reflectance `F0 = ((n - 1)/(n + 1))^2`. */
export function fresnelF0(ior) {
  const n = Number(ior);
  if (!Number.isFinite(n) || n <= 0) return 0.04;
  const r = (n - 1) / (n + 1);
  return r * r;
}

/** Thermal diffusivity `k / (rho * c)` in `mm^2/s`. */
export function thermalDiffusivityMm2PerS(conductivity, density, specificHeat) {
  if (!(density > 0) || !(specificHeat > 0)) return 0;
  return (conductivity / (density * specificHeat)) * 1e6;
}

/** Mean sound absorption across the 6 octave bands, or `null` if absent. */
export function meanAbsorption(bands) {
  if (!Array.isArray(bands) || bands.length === 0) return null;
  let sum = 0;
  for (const v of bands) sum += v;
  return sum / bands.length;
}

/** Mass-law transmission loss `20 * log10(rho * t * f) - 47` in dB, or `null`. */
export function transmissionLossDb(density, thicknessM, freqHz = 500) {
  if (!(density > 0) || !(thicknessM > 0) || !(freqHz > 0)) return null;
  return Math.max(0, 20 * Math.log10(density * thicknessM * freqHz) - 47);
}

/** Stopping distance `v^2 / (2 * mu * g)` in metres for speed `v` (default 1.4 m/s). */
export function slipStoppingDistanceM(mu, speedMs = 1.4, g = 9.81) {
  if (!(mu > 0)) return null;
  return (speedMs * speedMs) / (2 * mu * g);
}

/** Classifies a catalog entry into one of the UI filter categories. */
export function materialCategory(entry) {
  if (entry.phase !== "solid" || entry.id.includes("glass")) return "fluid";
  if (entry.metal) return "metal";
  const id = entry.id;
  if (
    id.includes("oak") || id.includes("pine") || id.includes("walnut")
    || id.includes("bark") || id.includes("wood") || id.includes("paper")
    || id.includes("leather") || id.includes("soil") || id.includes("leaf")
    || id.includes("rubber") || id.includes("wax") || id.includes("skin")
    || id.includes("milk") || id.includes("soap")
  ) {
    return "wood";
  }
  if (
    id.includes("wool") || id.includes("cotton") || id.includes("linen")
    || id.includes("velvet") || id.includes("satin") || id.includes("carpet")
    || id.includes("cloth") || id.includes("felt")
  ) {
    return "cloth";
  }
  return "stone";
}

/** Collects the unique sorted source keys cited by one `entrySources` record. */
export function uniqueSourceKeys(sourceRecord) {
  if (!sourceRecord || typeof sourceRecord !== "object") return [];
  const keys = new Set();
  for (const [field, val] of Object.entries(sourceRecord)) {
    if (field === "id" || typeof val !== "string" || !val) continue;
    keys.add(val);
  }
  return [...keys].sort((a, b) => {
    if (a === "estimate") return 1;
    if (b === "estimate") return -1;
    return a.localeCompare(b);
  });
}
