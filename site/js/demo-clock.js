// demo-clock.js — how much simulated time a demo page asks its engine for.
//
// Shared by the demos whose state lives in the URL hash (reaction rates,
// heat, flames). Each page's state holds a `speed` (simulated seconds per
// real second) and a `t` (a linked moment to hold still, or null while
// live). The engine bridges step at a fixed dt and cap the steps per call,
// so long jumps are cut into slices.

// A frame never asks for more than this much real time (a tab left in the
// background should not jump decades ahead on its return).
export const MAX_FRAME = 0.1;

// Simulated seconds to run for a frame that took `realSeconds`, or null while
// a linked moment (`t=`) is held still until the reader restarts it.
export function frameAdvance(state, realSeconds) {
  if (state.t !== null) return null;
  const clamped = Number.isFinite(realSeconds) ? Math.max(0, Math.min(MAX_FRAME, realSeconds)) : 0;
  return clamped * state.speed;
}

// The slices, in seconds, that add up to a pre-run of `t` seconds:
// e.g. 9000 in 3600 s slices → [3600, 3600, 1800]. Nothing for a null or zero `t`.
export function preRunSlices(t, slice) {
  const slices = [];
  for (let left = t ?? 0; left > 0; left -= slice) slices.push(Math.min(slice, left));
  return slices;
}
