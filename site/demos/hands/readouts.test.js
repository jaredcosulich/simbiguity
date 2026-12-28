import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { READOUT, readoutText } from "./readouts.js";

const sample = {
  time: 1.234, held: 1, strain: 42.4, sag: 4.905, book: 29.51, marble: -6.07,
  wardrobeLift: 0.004, wardrobeMoved: 36.2, door: 0.0012, drawer: 30, pin: 33.4, precision: 1,
};

describe("READOUT", () => {
  // The slots must match Readouts::slot in Rust: 14 slots, 0..13 in order.
  it("numbers the fourteen readouts 0 to 13", () => {
    assert.deepEqual(Object.values(READOUT), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]);
    assert.equal(READOUT.boxTilt, 12);
    assert.equal(READOUT.marbleSpeed, 13);
  });
});

describe("readoutText", () => {
  // Every number is written with its unit at a sensible precision.
  it("formats each readout with its unit", () => {
    const t = readoutText(sample);
    assert.equal(t.time, "1.23 s");
    assert.equal(t.held, "the book");
    assert.equal(t.strain, "42 %");
    assert.equal(t.sag, "4.9 mm");
    assert.equal(t.door, "0.0°");
    assert.equal(t.drawer, "30.0 cm");
    assert.equal(t.pin, "33 mm in");
    assert.equal(t.precision, "on");
  });

  // -1 means an empty hand; every piece of the puzzle box reads as the box;
  // a body with no name still reads as something.
  it("names what is held", () => {
    assert.equal(readoutText({ ...sample, held: -1 }).held, "nothing");
    assert.equal(readoutText({ ...sample, held: 4 }).held, "the puzzle box");
    assert.equal(readoutText({ ...sample, held: 12 }).held, "body 12");
  });

  // A pin short of the keyhole is "not in", not a negative depth.
  it("says when the pin is not in", () => {
    assert.equal(readoutText({ ...sample, pin: -12 }).pin, "not in");
    assert.equal(readoutText({ ...sample, precision: 0 }).precision, "off");
  });
});
