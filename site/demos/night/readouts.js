// readouts.js — the text beside the "night vision" picture: how much light
// there is, what the eye is adapted to, which cells are doing the seeing,
// and how much colour and detail survive. Pure apart from `writeReadouts`,
// so it is tested in Node.

/** A luminance or illuminance with sensible significant figures. */
export function fmt(x) {
  if (!Number.isFinite(x)) return "–";
  if (x >= 100) return x.toFixed(0);
  if (x >= 1) return x.toFixed(1);
  return x.toPrecision(2);
}

/**
 * Which kind of vision a cone share `m` means: photopic (cones only),
 * scotopic (rods only) or mesopic (both). Pure.
 */
export function regime(m) {
  if (m >= 0.999) return "Photopic: cones only";
  if (m <= 0.001) return "Scotopic: rods only";
  return `Mesopic: ${Math.round(m * 100)} % cones`;
}

/** Seconds as "45 s" or "2 min 05 s". */
export function clock(seconds) {
  const s = Math.floor(seconds);
  if (s < 60) return `${s} s`;
  return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s`;
}

/**
 * The readout lines for `r` (from `Night.readouts()`). Pure.
 * @param {{ mode: string, lux: number, adaptation: number, cones: number, redColour: number, acuity: number, seconds: number, vision: boolean }} r
 */
export function readoutText(r) {
  return {
    light: `${fmt(r.lux)} lux`,
    adapted: `${fmt(r.adaptation)} cd/m²`,
    regime: regime(r.cones),
    red: r.vision ? `${Math.round(r.redColour * 100)} %` : "100 % (camera)",
    acuity: r.vision ? `${r.acuity.toFixed(0)} cycles/°` : "– (camera)",
    time: r.mode === "hall" ? clock(r.seconds) : "–",
  };
}

/** Writes each `readoutText` entry into the element `r-<key>` of `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) doc.getElementById(`r-${key}`).textContent = value;
}
