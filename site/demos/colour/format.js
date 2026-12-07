// format.js — small pure helpers that turn the colour bridge's numbers into
// the words and positions the page shows. No DOM, so tested in Node.

/** A whole-number percentage of a fraction: 0.456 → 46. */
export function percent(fraction) {
  return Math.round(fraction * 100);
}

/** A restorer's recipe as one line: "Ultramarine 12.5 %, Chalk 40 %". */
export function recipeText(recipe) {
  return recipe.map((p) => `${p.name} ${p.percent} %`).join(", ");
}

/**
 * Where black-body mark `i` sits under the strip: `at` (0–1 along it) as a
 * CSS left, and a staggered top in three rows so neighbouring labels do not
 * overlap.
 */
export function markOffset(at, i) {
  return { left: `${at * 100}%`, top: `${(i % 3) * 1.9}rem` };
}

/**
 * The top of a curve chart's scale: 10 % above the highest value, and never
 * below 0.055, so a near-black pigment's curve is not blown up to fill it.
 */
export function curveTop(lines) {
  return Math.max(0.05, ...lines.flatMap((l) => l.values)) * 1.1;
}
