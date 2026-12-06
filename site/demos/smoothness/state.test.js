import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, stateFromHash, toggled } from "./state.js";

const DEFAULTS = { taa: true, interpolate: true, drift: true, heavy: false, paused: false };

describe("stateFromHash", () => {
  // An empty or missing hash is the page's opening view: everything that
  // makes motion smooth is on, nothing heavy has happened, time runs.
  it("defaults to smooth and running", () => {
    assert.deepEqual(stateFromHash(""), DEFAULTS);
    assert.deepEqual(stateFromHash(undefined), DEFAULTS);
  });

  // Every key is read: the capture-friendly still view the scenarios use
  // turns drift off and pauses.
  it("reads every key of a full hash", () => {
    assert.deepEqual(stateFromHash("#taa=0&interp=0&drift=0&heavy=1&paused=1"), {
      taa: false, interpolate: false, drift: false, heavy: true, paused: true,
    });
  });

  // A bare key means on and only "0" means off, so `#paused` alone pauses.
  it("treats a bare key as on", () => {
    assert.equal(stateFromHash("#paused").paused, true);
    assert.equal(stateFromHash("#taa=1").taa, true);
  });
});

describe("hashFromState", () => {
  // The default view has no hash at all, so the plain URL is canonical.
  it("writes nothing for the defaults", () => {
    assert.equal(hashFromState(DEFAULTS), "");
  });

  // Only what differs from the defaults is written, in a fixed order.
  it("lists only the changed switches", () => {
    assert.equal(hashFromState({ ...DEFAULTS, taa: false, paused: true }), "#taa=0&paused=1");
  });

  // Reading back a written hash gives the same state, for every one of
  // the 32 combinations of the five switches.
  it("round-trips every combination", () => {
    const keys = Object.keys(DEFAULTS);
    for (let bits = 0; bits < 32; bits++) {
      const s = Object.fromEntries(keys.map((k, i) => [k, Boolean(bits & (1 << i))]));
      assert.deepEqual(stateFromHash(hashFromState(s)), s);
    }
  });
});

describe("toggled", () => {
  // Pressing a switch flips just that switch and leaves the state passed
  // in untouched.
  it("flips one switch", () => {
    const s = { ...DEFAULTS };
    assert.deepEqual(toggled(s, "taa"), { ...DEFAULTS, taa: false });
    assert.deepEqual(toggled(toggled(s, "paused"), "paused"), DEFAULTS);
    assert.deepEqual(s, DEFAULTS);
  });

  // The heavy moment only switches on: books that fell stay fallen.
  it("never turns the heavy moment back off", () => {
    const once = toggled(DEFAULTS, "heavy");
    assert.equal(once.heavy, true);
    assert.equal(toggled(once, "heavy").heavy, true);
  });
});
