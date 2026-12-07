// How the acoustics demo writes numbers on the page. Pure functions, so
// each is tested on its own.

/** "clear" when nothing was filtered (20 kHz or more), else where the muffling starts. */
export function muffleText(cutoffHz) {
  return cutoffHz >= 20000 ? "clear" : `muffled above ${Math.round(cutoffHz)} Hz`;
}

/** An octave band's label for the table: 500 stays "500", 2000 becomes "2 k". */
export function bandLabel(hz) {
  return hz >= 1000 ? `${hz / 1000} k` : String(hz);
}

/** A 0–1 fraction as a whole percentage: 0.256 → "26%". */
export function percent(fraction) {
  return `${Math.round(fraction * 100)}%`;
}

/** Seconds to two places: 1.2690 → "1.27 s". */
export function seconds(s) {
  return `${s.toFixed(2)} s`;
}

/** A level in decibels to one place: 21.63 → "21.6 dB". */
export function decibels(db) {
  return `${db.toFixed(1)} dB`;
}

/** A length in metres as the slider readouts show it: 2.4 → "2.4 m". */
export function metres(m) {
  return `${m} m`;
}

/** A catalog id as a picker label: "wool-carpet" → "wool carpet". */
export function materialLabel(id) {
  return id.replace(/-/g, " ");
}
