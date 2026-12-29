import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { READOUT, lockLabel, pawlLabel, readoutText } from "./readouts.js";

const SAMPLE = {
  time: 1.234,
  door: 47.06,
  locked: 0,
  drawer: 38.04,
  lever: -40,
  lamp: 12.345,
  sleeping: 2,
  atwoodAccel: 3.27,
  atwoodTension: 13.08,
  sash: 25.0,
  sashTension: 29.43,
  sashParted: 0,
  tackleTension: 98.1,
  tackle: 12.0,
  gearDriver: 0,
  gearFollower: 0,
  gearRatio: 0,
  ratchetClicks: 0,
  ratchetSlipMrad: 0,
  ratchetPawl: 1,
  ratchetReleasedRad: 0,
  lockBoltMm: 0,
  lockThrown: 0,
  lockBlockedLever: 0,
  lockBlockedMm: 0,
  clockTicks: 0,
  clockInterval: 0,
  clockLength: 0.9936,
};

describe("readoutText", () => {
  // Each number gets its unit and a sensible number of decimals: time to
  // the hundredth of a second, angles and travel to a tenth.
  it("writes each readout with its unit", () => {
    assert.deepEqual(readoutText(SAMPLE), {
      time: "1.23 s",
      door: "47.1°",
      locked: "free",
      drawer: "38.0 cm",
      lever: "-40.0°",
      lamp: "12.3°",
      sleeping: "2 of 11",
      atwoodAccel: "3.27 m/s²",
      atwoodTension: "13.08 N",
      sash: "25.0 cm",
      sashTension: "29.4 N",
      sashParted: "intact",
      tackleTension: "98.1 N",
      tackle: "12.0 cm",
      clockworkGears: "at rest (21/9 = 2.333)",
      clockworkRatchet: "at rest (20 teeth, pawl engaged)",
      clockworkLock: "locked — bolt 0.0 mm",
      clockworkClock: "stopped (L=0.994\u00a0m, ½·2π√(L/g)=1.000\u00a0s)",
    });
  });

  // The engine reports the lock as 1 or 0; the panel says it in words.
  it("says locked when the lock reads 1", () => {
    assert.equal(readoutText({ ...SAMPLE, locked: 1 }).locked, "locked");
    assert.equal(readoutText({ ...SAMPLE, sashParted: 1 }).sashParted, "parted");
  });

  // Active clockwork readouts show the measured gear ratio, ratchet slip
  // and runback, blocking lever or open bolt, and ticking interval.
  it("formats active clockwork bench readouts alongside textbook values", () => {
    const active = readoutText({
      ...SAMPLE,
      gearDriver: 1.0,
      gearRatio: 2.33333,
      ratchetClicks: 20,
      ratchetSlipMrad: 0.3,
      ratchetPawl: 1,
      lockBlockedLever: 3,
      lockBlockedMm: 1.0,
      clockTicks: 15,
      clockInterval: 1.002,
      clockLength: 0.9936,
    });
    assert.equal(active.clockworkGears, "follower 2.333 turns per turn (21/9)");
    assert.equal(active.clockworkRatchet, "slipped 0.3 mrad under 5 N·m (20 clicks)");
    assert.equal(active.clockworkLock, "stopped: lever 3 is 1 mm out of its gate");
    assert.equal(
      active.clockworkClock,
      "tick every 1.002\u00a0s (L=0.994\u00a0m, ½·2π√(L/g)=1.000\u00a0s)",
    );

    const releasedAndOpen = readoutText({
      ...SAMPLE,
      ratchetPawl: 0,
      ratchetReleasedRad: 46.61,
      lockThrown: 1,
      lockBoltMm: 12.0,
      clockTicks: 1,
      clockInterval: 0,
    });
    assert.equal(releasedAndOpen.clockworkRatchet, "pawl lifted — ran back 46.61 rad");
    assert.equal(releasedAndOpen.clockworkLock, "open — bolt 12.0 mm (5 gates aligned)");
    assert.equal(releasedAndOpen.clockworkClock, "1 ticks (L=0.994\u00a0m)");
  });
});

describe("lockLabel", () => {
  // The lock button says what pressing it will do: lock a free door, or
  // solve the puzzle that unlocks a locked one.
  it("names the next thing the lock button does", () => {
    assert.equal(lockLabel(0), "Lock the door");
    assert.equal(lockLabel(1), "Solve the puzzle (unlock)");
  });
});

describe("pawlLabel", () => {
  // The ratchet pawl button reflects whether the pawl is engaged or lifted.
  it("reflects whether the ratchet pawl is engaged or lifted", () => {
    assert.equal(pawlLabel(1), "Release pawl");
    assert.equal(pawlLabel(0), "Pawl lifted");
  });
});

describe("READOUT", () => {
  // The slot numbers match the Rust bridge's readout order.
  it("numbers the slots 0 to 27", () => {
    assert.deepEqual(
      Object.values(READOUT),
      Array.from({ length: 28 }, (_, i) => i),
    );
  });
});
