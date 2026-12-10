// readouts.js — the Mechanisms panel's numbers: which ABI slot holds
// each, and how each is written for a visitor. Rust measures; this only
// formats.

/** Readout slots for `physics_mech_readout`. */
export const READOUT = Object.freeze({
  time: 0,
  door: 1,
  locked: 2,
  drawer: 3,
  lever: 4,
  lamp: 5,
  sleeping: 6,
  atwoodAccel: 7,
  atwoodTension: 8,
  sash: 9,
  sashTension: 10,
  sashParted: 11,
  tackleTension: 12,
  tackle: 13,
});

/** The panel's text for a set of readouts. */
export function readoutText(r) {
  return {
    time: `${r.time.toFixed(2)} s`,
    door: `${r.door.toFixed(1)}°`,
    locked: r.locked === 1 ? "locked" : "free",
    drawer: `${r.drawer.toFixed(1)} cm`,
    lever: `${r.lever.toFixed(1)}°`,
    lamp: `${r.lamp.toFixed(1)}°`,
    sleeping: `${r.sleeping} of 11`,
    atwoodAccel: `${(r.atwoodAccel ?? 0).toFixed(2)} m/s²`,
    atwoodTension: `${(r.atwoodTension ?? 0).toFixed(2)} N`,
    sash: `${(r.sash ?? 0).toFixed(1)} cm`,
    sashTension: `${(r.sashTension ?? 0).toFixed(1)} N`,
    sashParted: r.sashParted === 1 ? "parted" : "intact",
    tackleTension: `${(r.tackleTension ?? 0).toFixed(1)} N`,
    tackle: `${(r.tackle ?? 0).toFixed(1)} cm`,
  };
}

/** The lock button's label: what pressing it will do next. */
export function lockLabel(locked) {
  return locked === 1 ? "Solve the puzzle (unlock)" : "Lock the door";
}
