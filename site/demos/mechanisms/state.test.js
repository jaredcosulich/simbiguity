import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { PRESET, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty or missing hash opens the room as built, with time running.
  it("defaults to the start, running", () => {
    assert.deepEqual(stateFromHash(""), { preset: "start", paused: false });
    assert.deepEqual(stateFromHash(undefined), { preset: "start", paused: false });
  });

  // The screenshot links name a preset and pause on it, so the picture
  // holds still while it is captured.
  it("reads a preset and the pause flag", () => {
    assert.deepEqual(stateFromHash("#preset=door-closing&paused=1"), {
      preset: "door-closing",
      paused: true,
    });
  });

  // A misspelt or made-up preset falls back to the start rather than
  // sending an unknown number to the engine.
  it("falls back to the start for an unknown preset", () => {
    assert.equal(stateFromHash("#preset=garage").preset, "start");
    assert.equal(stateFromHash("#preset=toString").preset, "start");
  });

  // Only "1" pauses; any other value leaves time running.
  it("pauses only on paused=1", () => {
    assert.equal(stateFromHash("#paused=0").paused, false);
    assert.equal(stateFromHash("#paused=yes").paused, false);
  });
});

describe("PRESET", () => {
  // The numbers match Rust's `Preset::from_index` order, which is how
  // the engine knows which moment the page asked for.
  it("numbers the presets 0 to 9 in the engine's order", () => {
    assert.deepEqual(Object.values(PRESET), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert.equal(PRESET["lamp-swinging"], 5);
    assert.equal(PRESET["block-and-tackle"], 9);
  });
});
