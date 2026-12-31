// format.js — pure display formatters and style helpers for the Shared
// Material Catalog page. No DOM access so every helper is unit-testable.

import { fresnelF0, linearRgbToHex, meanAbsorption } from "./state.js";

export const SERIES_COLOURS = Object.freeze(["#9a5b25", "#2d648c", "#7c3b5e"]);

export const PROPERTY_LABELS = Object.freeze({
  albedo: "Base colour (albedo)",
  roughness: "Roughness",
  ior: "Index of refraction",
  density: "Density",
  friction: "Static friction μs",
  frictionKinetic: "Kinetic friction μk",
  youngsModulus: "Young's modulus",
  poissonRatio: "Poisson's ratio",
  lossFactor: "Loss factor",
  conductivity: "Thermal conductivity",
  specificHeat: "Specific heat",
  emissivity: "Emissivity",
  absorption: "Sound absorption",
  barrierThickness: "Barrier thickness",
});

/** Formats a finite number with `digits` decimal places, or `"–"` when absent. */
export function fmt(n, digits = 2) {
  if (n === null || n === undefined || !Number.isFinite(n)) return "–";
  return Number(n).toFixed(digits);
}

/** Formats density in `kg/m³`, grouping hundreds and above as integers. */
export function fmtDensity(n) {
  if (!Number.isFinite(n)) return "–";
  return n >= 100
    ? `${Math.round(n).toLocaleString("en-US")} kg/m³`
    : `${n.toFixed(2)} kg/m³`;
}

/** Formats thermal conductivity `k` in `W/(m·K)` with adaptive precision. */
export function fmtK(k) {
  if (!Number.isFinite(k)) return "–";
  if (k >= 10) return `${k.toFixed(0)} W/(m·K)`;
  if (k >= 1) return `${k.toFixed(2)} W/(m·K)`;
  return `${k.toFixed(3)} W/(m·K)`;
}

/** Builds a CSS layered gradient evoking albedo, roughness and metalness. */
export function swatchBackground(entry) {
  if (!entry.look) {
    if (entry.phase === "gas") {
      return "linear-gradient(135deg, #e7f0f8 0%, #f6f9fc 55%, #dbe7f2 100%)";
    }
    return "linear-gradient(135deg, #d7e4ef 0%, #eef4f8 100%)";
  }
  const hex = linearRgbToHex(entry.look.albedo);
  const r = entry.look.roughness;
  const f0 = fresnelF0(entry.look.ior);
  const specSize = Math.round(14 + r * 54);
  const specAlpha = entry.metal
    ? (0.55 - r * 0.3).toFixed(2)
    : (0.12 + (1 - r) * 0.45 + f0 * 0.5).toFixed(2);
  const shadeAlpha = (0.14 + r * 0.16).toFixed(2);
  const glint = entry.metal
    ? `radial-gradient(ellipse ${specSize}% ${Math.round(specSize * 0.85)}% at 28% 26%, rgba(255,255,255,${specAlpha}) 0%, transparent 70%), linear-gradient(135deg, rgba(255,255,255,0.22) 0%, transparent 45%, rgba(0,0,0,0.28) 100%)`
    : `radial-gradient(ellipse ${specSize}% ${Math.round(specSize * 0.85)}% at 28% 24%, rgba(255,255,255,${specAlpha}) 0%, transparent 72%), linear-gradient(160deg, rgba(255,255,255,0.06) 0%, rgba(0,0,0,${shadeAlpha}) 100%)`;
  return `${glint}, ${hex}`;
}

/** Summarizes a material's tactile warmth, grip, and acoustics in one line. */
export function sensoryTagline(entry) {
  const k = entry.heat.conductivity;
  const feel = k >= 10
    ? "feels icy to touch"
    : k >= 1.5
      ? "feels cool underfoot"
      : k >= 0.12
        ? "feels warm & grounded"
        : "strongly insulating";
  const avgA = meanAbsorption(entry.sound.absorption);
  const sound = avgA === null
    ? "transmits bulk sound"
    : avgA >= 0.2
      ? "absorbs high notes"
      : avgA >= 0.07
        ? "moderate damping"
        : "reflects nearly all sound";
  const mu = entry.mechanics.friction;
  const grip = mu === null
    ? "fluid"
    : mu >= 0.7
      ? "high grip"
      : mu >= 0.45
        ? "steady grip"
        : "low grip";
  return `${feel} · ${grip} · ${sound}`;
}

/** Explains how finish and wetness affect a floor's clearcoat layer. */
export function formatClearcoatNote(dry, wet, finish) {
  if (wet.clearcoat > dry.clearcoat + 0.005) {
    return "Wetness builds a glossy dielectric water film over the base surface (live from materials.surface()).";
  }
  if (dry.clearcoat > 0 && wet.clearcoat > 0) {
    return `Base catalog clearcoat (${fmt(dry.clearcoat, 2)}) is already present under ${finish}; wetness darkens the substrate and tightens gloss.`;
  }
  return `No clearcoat on ${finish} dry surface; raise wetness or pick Varnished to add a dielectric film.`;
}
