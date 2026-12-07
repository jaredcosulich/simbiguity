import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { PRESET, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash opens the room at rest, running.
  it("reads an empty hash as the start, running", () => {
    assert.deepEqual(stateFromHash(""), { preset: "start", paused: false });
    assert.deepEqual(stateFromHash(undefined), { preset: "start", paused: false });
  });

  // A link can name a moment and freeze it, for screenshots.
  it("reads a preset and the pause flag", () => {
    assert.deepEqual(stateFromHash("#preset=box-tilted&paused=1"), { preset: "box-tilted", paused: true });
  });

  // A preset the page does not know (or an inherited name like
  // "toString") falls back to the start rather than breaking the page.
  it("falls back to start for an unknown preset", () => {
    assert.equal(stateFromHash("#preset=flying").preset, "start");
    assert.equal(stateFromHash("#preset=toString").preset, "start");
  });
});

describe("PRESET", () => {
  // The numbers must match Preset::from_index in Rust: 0..8 in order.
  it("numbers the nine presets 0 to 8", () => {
    assert.deepEqual(Object.values(PRESET), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.equal(PRESET["pin-in-keyhole"], 8);
  });
});
