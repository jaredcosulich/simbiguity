import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULTS, hashFromState, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default whole-house plan: listener at 2 m in front row, doors closed.
  it("gives the defaults for an empty hash", () => {
    assert.deepEqual(stateFromHash(""), { ...DEFAULTS });
  });

  // A linked moment is read back: standing at 13 m in the back row with doors open.
  it("reads a linked moment including row and materials", () => {
    const s = stateFromHash("#x=13&row=1&door=open&hallFloor=oak");
    assert.equal(s.x, 13);
    assert.equal(s.row, 1);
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

  // Only "open" opens the doors and only "1" selects the back row.
  it("treats unknown door or row flags as default", () => {
    const s = stateFromHash("#door=ajar&row=2");
    assert.equal(s.door, "closed");
    assert.equal(s.row, 0);
  });

  // Simulation source, clock probe, and rigid-body book drop hash flags are parsed and normalized.
  it("reads source clock and drop flags from the hash", () => {
    const s = stateFromHash("#source=open-pipe&clock=1&drop=1");
    assert.equal(s.source, "open-pipe");
    assert.equal(s.clock, true);
    assert.equal(s.drop, true);

    const bad = stateFromHash("#source=kazoo&clock=yes&drop=0");
    assert.equal(bad.source, "clock");
    assert.equal(bad.clock, false);
    assert.equal(bad.drop, false);
  });

  // The listener cannot stand past the east end of the 20 m house: x = 30 is pulled back to 19.7 m.
  it("keeps the listener inside the 20 m house", () => {
    assert.ok(Math.abs(stateFromHash("#x=30").x - 19.7) < 1e-12);
    assert.ok(Math.abs(stateFromHash("#x=0").x - 0.3) < 1e-12);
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
    const state = { ...DEFAULTS, x: 13, row: 1, door: "open", libFloor: "oak", source: "string", clock: true, drop: true };
    const hash = hashFromState(state);
    assert.equal(hash, "#x=13&row=1&door=open&source=string&clock=1&drop=1&libFloor=oak");
    assert.deepEqual(stateFromHash(hash), state);
  });
});
