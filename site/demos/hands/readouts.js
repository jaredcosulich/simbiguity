// readouts.js — the Hands panel's numbers: which ABI slot holds each, and
// how each is written for a visitor. Rust measures; this only formats.

/** Readout slots for `physics_hands_readout`. */
export const READOUT = Object.freeze({
  time: 0, held: 1, strain: 2, sag: 3, book: 4, marble: 5, wardrobeLift: 6,
  wardrobeMoved: 7, door: 8, drawer: 9, pin: 10, precision: 11,
  boxTilt: 12, marbleSpeed: 13,
});

/** What each body number is, for the "holding" line. */
const NAMES = Object.freeze({
  1: "the book", 2: "the puzzle box", 3: "the puzzle box", 4: "the puzzle box",
  5: "the puzzle box", 6: "the puzzle box", 7: "the marble", 8: "the wardrobe",
  9: "the door", 10: "the drawer", 13: "the pin",
});

/** The panel's text for a set of readouts. */
export function readoutText(r) {
  return {
    time: `${r.time.toFixed(2)} s`,
    held: r.held < 0 ? "nothing" : (NAMES[r.held] ?? `body ${r.held}`),
    strain: `${r.strain.toFixed(0)} %`,
    sag: `${r.sag.toFixed(1)} mm`,
    book: `${r.book.toFixed(1)} cm`,
    marble: `${r.marble.toFixed(1)} cm`,
    wardrobeLift: `${r.wardrobeLift.toFixed(1)} mm`,
    wardrobeMoved: `${r.wardrobeMoved.toFixed(1)} cm`,
    door: `${r.door.toFixed(1)}°`,
    drawer: `${r.drawer.toFixed(1)} cm`,
    pin: r.pin > 0 ? `${r.pin.toFixed(0)} mm in` : "not in",
    precision: r.precision === 1 ? "on" : "off",
  };
}
