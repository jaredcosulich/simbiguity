// readouts.js — the numbers beside the sun demo's room: where the sun is,
// how bright it and the sky are, and the day's sunrise and sunset. Pure
// apart from `writeReadouts`, so it is tested in Node.

import { clock } from "./state.js";

const COMPASS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

/** A bearing in degrees as "247° WSW"-style text (8 points). Pure. */
export function bearing(deg) {
  return `${Math.round(deg)}° ${COMPASS[Math.round((((deg % 360) + 360) % 360) / 45) % 8]}`;
}

/** Lux with thousands shown as "k", and night-time light (under 10 lx) to two significant figures. Pure. */
export function lux(v) {
  if (!(v > 0)) return "0 lx";
  if (v < 10) return `${v.toPrecision(2)} lx`;
  return v >= 1000 ? `${(v / 1000).toFixed(v >= 10000 ? 0 : 1)} klx` : `${Math.round(v)} lx`;
}

/**
 * The readout lines for `r` (from `Sun.readouts()`). Pure.
 */
export function readoutText(r) {
  const polar = !Number.isFinite(r.sunrise);
  return {
    elevation: `${r.elevation.toFixed(1)}°`,
    azimuth: bearing(r.azimuth),
    sun: r.elevation > 0 ? lux(r.sunLux) : "set",
    sky: lux(r.skyLux),
    sunrise: polar ? (r.dayLength >= 24 ? "never sets" : "never rises") : clock(r.sunrise),
    noon: clock(r.noon),
    sunset: polar ? "—" : clock(r.sunset),
    day: `${r.dayLength.toFixed(2)} h`,
    declination: `${r.declination >= 0 ? "+" : ""}${r.declination.toFixed(2)}°`,
    airmass: r.elevation > 0 ? r.airMass.toFixed(2) : "—",
    ...moonText(r),
  };
}

/**
 * Names which of the four cardinal window facings (north, east, south, west)
 * would show a Moon at `(altitude, azimuth)` degrees. Pure.
 */
export function moonWindowHint(altitude, azimuth, sunElevation = NaN) {
  if (!Number.isFinite(altitude) || altitude <= 0) return "Below the horizon";
  if (Number.isFinite(sunElevation) && sunElevation > 0) return "Hidden in daylight";
  const az = ((azimuth % 360) + 360) % 360;
  const facings = [
    ["south", 180],
    ["north", 0],
    ["east", 90],
    ["west", 270],
  ];
  const visible = facings
    .map(([name, deg]) => ({
      name,
      diff: Math.abs((((az - deg) + 540) % 360) - 180),
    }))
    .filter(({ diff }) => diff < 85)
    .map(({ name }) => name);
  if (visible.length === 0) return "Below the horizon";
  const article = (w) => (w === "east" ? "an" : "a");
  if (visible.length === 1) {
    return `Moon visible through ${article(visible[0])} ${visible[0]}-facing window`;
  }
  return `Moon visible through ${article(visible[0])} ${visible[0]}- or ${visible[1]}-facing window`;
}

/** The moon and star readout lines for `r`; empty if the readouts carry no moon. Pure. */
export function moonText(r) {
  if (!Number.isFinite(r.moonAltitude)) return {};
  const up = r.moonAltitude > 0;
  return {
    "moon-alt": `${r.moonAltitude.toFixed(1)}°`,
    "moon-az": bearing(r.moonAzimuth),
    "moon-phase": `${r.moonPhase}, ${Math.round(100 * r.moonLit)}% lit`,
    "moon-window": moonWindowHint(r.moonAltitude, r.moonAzimuth, r.elevation),
    "moon-lux": up ? lux(r.moonLux) : "down",
    moonrise: clock(r.moonrise),
    moonset: clock(r.moonset),
    glow: lux(r.glowLux),
  };
}

/** The sun's colour as a CSS swatch (sRGB-encoded). Pure. */
export function swatch(rgb) {
  const enc = (c) => {
    const v = Math.max(0, Math.min(1, c));
    return Math.round(255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055));
  };
  return `rgb(${enc(rgb[0])}, ${enc(rgb[1])}, ${enc(rgb[2])})`;
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) doc.getElementById(`r-${key}`).textContent = value;
}
