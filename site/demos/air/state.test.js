import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default view: the sunbeam room with its air on,
  // the motes moving, float targets used when the browser has them.
  it("reads an empty hash as the default view", () => {
    assert.deepEqual(stateFromHash(""), { room: "sunbeam", air: true, t: null, noFloat: false });
  });

  // Every setting can be named in the hash, so any view is a link.
  it("reads every setting from the hash", () => {
    assert.deepEqual(stateFromHash("#room=hallway&air=off&t=4&nofloat"), {
      room: "hallway",
      air: false,
      t: 4,
      noFloat: true,
    });
  });

  // A room that does not exist, or a time that is negative or not a
  // number, falls back to the default instead of breaking the page.
  it("ignores unknown rooms and bad times", () => {
    const s = stateFromHash("#room=attic&t=-2");
    assert.equal(s.room, "sunbeam");
    assert.equal(s.t, null);
    assert.equal(stateFromHash("#t=soon").t, null);
  });

  // Time zero is a real held time, the motes at their seeded start, not
  // the same as no time at all.
  it("keeps a held time of zero", () => {
    assert.equal(stateFromHash("#room=study&t=0").t, 0);
  });
});

describe("hashFromState", () => {
  // The default view has an empty hash, so the plain page URL stays clean.
  it("leaves defaults out of the hash", () => {
    assert.equal(hashFromState({ room: "sunbeam", air: true, t: null, noFloat: false }), "");
  });

  // Writing a state and reading it back gives the same state.
  it("round-trips every setting", () => {
    const s = { room: "study", air: false, t: 2.5, noFloat: true };
    assert.equal(hashFromState(s), "#room=study&air=off&t=2.5&nofloat");
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});
