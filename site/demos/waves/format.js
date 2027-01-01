// How the waves demo writes its numbers. Pure functions: no DOM, no WASM.
// Anything that is not a finite number (the engine answers NaN before it has
// measured anything) shows as a dash.

const DASH = "–";

/** A frequency in hertz to one decimal place: 110 → "110.0 Hz". */
export function hz(f) {
  return Number.isFinite(f) ? `${f.toFixed(1)} Hz` : DASH;
}

/** A distance in metres to the millimetre: 0.2 → "0.200 m". */
export function metres(m) {
  return Number.isFinite(m) ? `${m.toFixed(3)} m` : DASH;
}

/** A length setting to the centimetre: 0.6 → "0.60 m". */
export function shortMetres(m) {
  return Number.isFinite(m) ? `${m.toFixed(2)} m` : DASH;
}

/** A fraction as a whole percentage: 0.2 → "20%". */
export function percent(fraction) {
  return Number.isFinite(fraction) ? `${Math.round(fraction * 100)}%` : DASH;
}

/** A Courant number to two places: 0.6 → "0.60". */
export function courant(c) {
  return Number.isFinite(c) ? c.toFixed(2) : DASH;
}

/** A dimensionless frequency ratio to three places: 1.59334 → "1.593". */
export function ratio(r) {
  return Number.isFinite(r) ? r.toFixed(3) : DASH;
}

/** A pitch offset in cents to one decimal place: 32.65 → "+32.7 cents", 0 → "0.0 cents". */
export function cents(c) {
  if (!Number.isFinite(c)) return DASH;
  if (Math.abs(c) < 0.05) return "0.0 cents";
  return `${c > 0 ? "+" : ""}${c.toFixed(1)} cents`;
}

/**
 * The first few resonances as a series: [286, 857, 1429, 2000] →
 * "286, 857, 1429, 2000, … Hz". Each is rounded to the nearest hertz.
 */
export function series(frequencies) {
  const shown = frequencies.filter(Number.isFinite).map((f) => Math.round(f));
  return shown.length ? `${shown.join(", ")}, … Hz` : DASH;
}
