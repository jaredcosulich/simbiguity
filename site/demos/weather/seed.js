// seed.js — reading the weather demo's seed box. A seed is a whole number
// from 0 to 2³² − 1 (the bridge takes a u32); anything else is ignored so
// the day on screen does not change. Pure, so it is tested in Node.

/**
 * The seed typed into the box, or `null` if it is not a valid seed. Pure.
 * @param {string} value the input's text
 * @returns {number | null}
 */
export function seedFromInput(value) {
  const text = String(value).trim();
  if (!/^\d+$/.test(text)) return null;
  const v = Number(text);
  return Number.isSafeInteger(v) && v < 2 ** 32 ? v : null;
}
