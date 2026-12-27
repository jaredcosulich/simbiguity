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
  gearDriver: 14,
  gearFollower: 15,
  gearRatio: 16,
  ratchetClicks: 17,
  ratchetSlipMrad: 18,
  ratchetPawl: 19,
  ratchetReleasedRad: 20,
  lockBoltMm: 21,
  lockThrown: 22,
  lockBlockedLever: 23,
  lockBlockedMm: 24,
  clockTicks: 25,
  clockInterval: 26,
  clockLength: 27,
});

function formatMm(mm) {
  return mm.toFixed(1).replace(/\.0$/, "");
}

function clockworkGearsText(r) {
  if ((r.gearDriver ?? 0) > 1e-3) {
    return `follower ${(r.gearRatio ?? 0).toFixed(3)} turns per turn (21/9)`;
  }
  return "at rest (21/9 = 2.333)";
}

function clockworkRatchetText(r) {
  if ((r.ratchetPawl ?? 1) === 0) {
    return `pawl lifted — ran back ${(r.ratchetReleasedRad ?? 0).toFixed(2)} rad`;
  }
  if ((r.ratchetClicks ?? 0) > 0) {
    return `slipped ${(r.ratchetSlipMrad ?? 0).toFixed(1)} mrad under 5 N·m (${Math.round(r.ratchetClicks)} clicks)`;
  }
  return "at rest (20 teeth, pawl engaged)";
}

function clockworkLockText(r) {
  if ((r.lockThrown ?? 0) === 1) {
    return `open — bolt ${(r.lockBoltMm ?? 0).toFixed(1)} mm (5 gates aligned)`;
  }
  if ((r.lockBlockedLever ?? 0) >= 1) {
    return `stopped: lever ${Math.round(r.lockBlockedLever)} is ${formatMm(r.lockBlockedMm ?? 0)} mm out of its gate`;
  }
  return `locked — bolt ${(r.lockBoltMm ?? 0).toFixed(1)} mm`;
}

function clockworkClockText(r) {
  const len = (r.clockLength ?? 0.994).toFixed(3);
  if ((r.clockInterval ?? 0) > 0) {
    return `tick every ${(r.clockInterval ?? 0).toFixed(3)}\u00a0s (L=${len}\u00a0m, ½·2π√(L/g)=1.000\u00a0s)`;
  }
  if ((r.clockTicks ?? 0) > 0) {
    return `${Math.round(r.clockTicks)} ticks (L=${len}\u00a0m)`;
  }
  return `stopped (L=${len}\u00a0m, ½·2π√(L/g)=1.000\u00a0s)`;
}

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
    clockworkGears: clockworkGearsText(r),
    clockworkRatchet: clockworkRatchetText(r),
    clockworkLock: clockworkLockText(r),
    clockworkClock: clockworkClockText(r),
  };
}

/** The lock button's label: what pressing it will do next. */
export function lockLabel(locked) {
  return locked === 1 ? "Solve the puzzle (unlock)" : "Lock the door";
}

/** The ratchet pawl button's label: whether the pawl is currently engaged. */
export function pawlLabel(engaged) {
  return engaged === 0 ? "Pawl lifted" : "Release pawl";
}
