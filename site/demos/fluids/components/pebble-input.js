// Dropping pebbles into the pond: a click on the water drops one where it
// lands; the "Drop a pebble" button drops one at the next of a fixed cycle
// of spots, so the same clicks always give the same ripples.

/** Where the button's pebbles land, as fractions of the pond's width, in turn. */
export const PEBBLE_SPOTS = Object.freeze([0.3, 0.7, 0.45, 0.6]);

/** The spot for the `n`th button press (0, 1, 2, …), cycling through PEBBLE_SPOTS. */
export function pebbleSpot(n) {
  return PEBBLE_SPOTS[((n % PEBBLE_SPOTS.length) + PEBBLE_SPOTS.length) % PEBBLE_SPOTS.length];
}

/**
 * How far across a box a pointer is, 0 at its left edge and 1 at its right.
 * @param {number} clientX the pointer's x on screen
 * @param {{ left: number, width: number }} rect the box on screen
 */
export function fractionAcross(clientX, rect) {
  return rect.width > 0 ? (clientX - rect.left) / rect.width : 0.5;
}

/**
 * Wires the pond's pebbles: a press on `canvas` (only while `isPond()`) and
 * a click on `button` both call `getSim().drop(fx)`.
 */
export function bindPebbles(canvas, button, isPond, getSim) {
  canvas.addEventListener("pointerdown", (e) => {
    if (!isPond()) return;
    getSim().drop(fractionAcross(e.clientX, canvas.getBoundingClientRect()));
  });
  let presses = 0;
  button.addEventListener("click", () => getSim().drop(pebbleSpot(presses++)));
}
