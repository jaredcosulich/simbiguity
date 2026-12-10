import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { READOUT, lockLabel, readoutText } from "./readouts.js";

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
    });
  });

  // The engine reports the lock as 1 or 0; the panel says it in words.
  it("says locked when the lock reads 1", () => {
    assert.equal(readoutText({ ...SAMPLE, locked: 1 }).locked, "locked");
    assert.equal(readoutText({ ...SAMPLE, sashParted: 1 }).sashParted, "parted");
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

describe("READOUT", () => {
  // The slot numbers match the Rust bridge's readout order.
  it("numbers the slots 0 to 13", () => {
    assert.deepEqual(Object.values(READOUT), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]);
  });
});
