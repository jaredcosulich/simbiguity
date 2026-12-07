import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { VIEWS, hashFromState, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty link opens the first tab, the candle, with no warm-up.
  it("defaults to the candle", () => {
    assert.deepEqual(stateFromHash(""), { view: "candle", warm: 0, swirl: false });
    assert.deepEqual(stateFromHash(undefined), { view: "candle", warm: 0, swirl: false });
  });

  // Each view name in the hash opens that view.
  it("reads every known view", () => {
    for (const view of VIEWS) assert.equal(stateFromHash(`#view=${view}`).view, view);
  });

  // A misspelt or unknown view falls back to the candle rather than a blank page.
  it("falls back on an unknown view", () => {
    assert.equal(stateFromHash("#view=volcano").view, "candle");
  });

  // Warm-up seconds are read, negatives and junk become 0, and huge values are capped at 20 s.
  it("reads and caps the warm-up", () => {
    assert.equal(stateFromHash("#warm=4").warm, 4);
    assert.equal(stateFromHash("#warm=-3").warm, 0);
    assert.equal(stateFromHash("#warm=abc").warm, 0);
    assert.equal(stateFromHash("#warm=500").warm, 20);
  });

  // Only the tank can be set swirling; on a room the flag is ignored.
  it("reads swirl for the tank only", () => {
    assert.equal(stateFromHash("#view=tank&swirl=1").swirl, true);
    assert.equal(stateFromHash("#view=kettle&swirl=1").swirl, false);
  });
});

describe("hashFromState", () => {
  // The default state needs no hash at all, so the plain page URL stays clean.
  it("is empty for the default view", () => {
    assert.equal(hashFromState({ view: "candle", warm: 0, swirl: false }), "");
  });

  // Every state written to the hash reads back the same: links round-trip.
  it("round-trips fluids views through the hash", () => {
    const states = [
      { view: "draught", warm: 0, swirl: false },
      { view: "tank", warm: 3, swirl: true },
      { view: "kettle", warm: 4, swirl: false },
    ];
    for (const s of states) assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});
