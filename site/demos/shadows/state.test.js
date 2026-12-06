import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { SIZE_LABELS, hashFromState, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the page's opening view: the chair under the bulb,
  // medium light size, float targets assumed.
  it("defaults to the bulb room at medium size", () => {
    assert.deepEqual(stateFromHash(""), { room: "bulb", size: 2, noFloat: false });
  });

  // Every key is read: the room, the size step and the simulated
  // missing-float browser.
  it("reads the room, size and nofloat keys", () => {
    assert.deepEqual(stateFromHash("#room=window&size=0&nofloat"), { room: "window", size: 0, noFloat: true });
  });

  // A room the page does not have, or a size step outside 0..3 (or not a
  // whole number), falls back to the default instead of reaching the bridge.
  it("ignores rooms and sizes the page does not offer", () => {
    assert.deepEqual(stateFromHash("#room=attic&size=4"), { room: "bulb", size: 2, noFloat: false });
    assert.equal(stateFromHash("#size=1.5").size, 2);
    assert.equal(stateFromHash("#size=-1").size, 2);
    assert.equal(stateFromHash("#size=3").size, 3);
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the opening view's link is the bare page.
  it("leaves defaults out", () => {
    assert.equal(hashFromState({ room: "bulb", size: 2, noFloat: false }), "");
    assert.equal(hashFromState({}), "");
  });

  // Every state survives a trip through the hash and back, so every view
  // is a shareable link.
  it("round-trips every room and size", () => {
    for (const room of ["bulb", "window", "lattice"]) {
      for (let size = 0; size < SIZE_LABELS.length; size++) {
        const s = { room, size, noFloat: size === 1 };
        assert.deepEqual(stateFromHash(hashFromState(s)), s);
      }
    }
  });
});
