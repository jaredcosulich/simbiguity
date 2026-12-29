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
  it("numbers the presets 0 to 15 in the engine order", () => {
    assert.deepEqual(
      Object.values(PRESET),
      [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    );
    assert.equal(PRESET["lamp-swinging"], 5);
    assert.equal(PRESET["block-and-tackle"], 9);
    assert.equal(PRESET["gears-turning"], 10);
    assert.equal(PRESET["ratchet-held"], 11);
    assert.equal(PRESET["wrong-key-stopped"], 12);
    assert.equal(PRESET["clock-ticking"], 13);
    assert.equal(PRESET["ratchet-released"], 14);
    assert.equal(PRESET["right-key-open"], 15);
  });

  // Clockwork preset URLs parse cleanly with their pause flag.
  it("reads clockwork presets from the URL hash", () => {
    assert.deepEqual(stateFromHash("#preset=gears-turning&paused=1"), {
      preset: "gears-turning",
      paused: true,
    });
    assert.deepEqual(stateFromHash("#preset=clock-ticking&paused=1"), {
      preset: "clock-ticking",
      paused: true,
    });
  });
});
