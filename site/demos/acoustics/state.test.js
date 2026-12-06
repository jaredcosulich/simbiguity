import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULTS, hashFromState, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default house: listener at 5 m, door closed.
  it("gives the defaults for an empty hash", () => {
    assert.deepEqual(stateFromHash(""), { ...DEFAULTS });
  });

  // A linked moment is read back: standing at 13 m with the door open.
  it("reads a linked moment", () => {
    const s = stateFromHash("#x=13&door=open&hallFloor=oak");
    assert.equal(s.x, 13);
    assert.equal(s.door, "open");
    assert.equal(s.hallFloor, "oak");
  });

  // Out-of-range sizes are clamped to the sliders' ends, and anything
  // unreadable falls back to its default.
  it("clamps and falls back", () => {
    const s = stateFromHash("#hallLength=99&libHeight=1&hallWidth=wide");
    assert.equal(s.hallLength, 20);
    assert.equal(s.libHeight, 2.4);
    assert.equal(s.hallWidth, DEFAULTS.hallWidth);
  });

  // Only "open" opens the door; any other value leaves it closed.
  it("treats anything but open as closed", () => {
    assert.equal(stateFromHash("#door=ajar").door, "closed");
  });

  // The listener cannot stand past the end of the house: with a 10 m hall
  // and an 8 m library, x = 30 is pulled back to 17.7 m.
  it("keeps the listener inside the house", () => {
    assert.ok(Math.abs(stateFromHash("#x=30").x - 17.7) < 1e-12);
  });
});

describe("hashFromState", () => {
  // The default state needs no hash at all.
  it("is empty for the defaults", () => {
    assert.equal(hashFromState({ ...DEFAULTS }), "");
  });

  // Only settings that differ from the defaults are written, and reading the
  // hash back gives the same state.
  it("round-trips through stateFromHash", () => {
    const state = { ...DEFAULTS, x: 13, door: "open", libFloor: "oak" };
    const hash = hashFromState(state);
    assert.equal(hash, "#x=13&door=open&libFloor=oak");
    assert.deepEqual(stateFromHash(hash), state);
  });
});
