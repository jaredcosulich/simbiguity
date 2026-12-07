// hold.js — how the weather demo runs a "held moment" (#t=4): the curtain
// and the rain are moved on exactly `t` seconds in ticks no longer than the
// bridge accepts, then stop. Pure, so it is tested in Node.

/** The bridge takes at most 0.1 s per tick; longer holds are run in slices. */
export const TICK_SLICE = 0.1;

/**
 * The tick lengths that add up to `t` seconds, none longer than `slice`:
 * `tickSlices(0.25)` is `[0.1, 0.1, 0.05]`. Pure.
 * @param {number} t seconds to run, 0 or more
 * @param {number} [slice] the longest tick, seconds
 * @returns {number[]}
 */
export function tickSlices(t, slice = TICK_SLICE) {
  const out = [];
  if (!(t > 0) || !(slice > 0)) return out;
  for (let left = t; left > 1e-9; left -= slice) out.push(Math.min(slice, left));
  return out;
}
