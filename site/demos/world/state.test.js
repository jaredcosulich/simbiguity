import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULTS, clampHour, clampSeed, hashFromState, stateFromHash } from "./state.js";

describe("clampHour", () => {
  // Clamps finite hours into the daylight slider range and falls back on non-finite values.
  it("clamps hours into supported daylight range", () => {
    assert.equal(clampHour(12.5), 12.5);
    assert.equal(clampHour(2.0), 5.5);
    assert.equal(clampHour(23.5), 20.5);
    assert.equal(clampHour(Number.NaN), DEFAULTS.hour);
  });
});

describe("clampSeed", () => {
  // Normalizes non-negative numbers to uint32 seeds and falls back on invalid input.
  it("normalizes valid seeds and falls back on invalid input", () => {
    assert.equal(clampSeed(7.9), 7);
    assert.equal(clampSeed(-3), DEFAULTS.seed);
    assert.equal(clampSeed(Number.NaN), DEFAULTS.seed);
  });
});

describe("stateFromHash", () => {
  // Returns defaults on empty hashes.
  it("returns defaults for empty hash", () => {
    assert.deepEqual(stateFromHash(""), { ...DEFAULTS });
  });

  // Parses bare place hashes combined with hour, door, seed and stream flags.
  it("parses bare places combined with query parameters", () => {
    assert.deepEqual(stateFromHash("#look-back&hour=18.5&door=shut&seed=9&stream=core&nofloat=1"), {
      place: "look-back",
      hour: 18.5,
      doorOpen: false,
      seed: 9,
      noFloat: true,
      pauseStream: true,
    });
  });

  // Parses explicit place query parameters and door open flags.
  it("parses explicit place query parameter and door open values", () => {
    const s = stateFromHash("#place=doorway&door=open&hour=7");
    assert.equal(s.place, "doorway");
    assert.equal(s.doorOpen, true);
    assert.equal(s.hour, 7);
  });

  // Ignores unknown place names and keeps the default place.
  it("ignores unknown place names", () => {
    assert.equal(stateFromHash("#unknown-place").place, DEFAULTS.place);
  });
});

describe("hashFromState", () => {
  // Produces an empty hash when state matches defaults.
  it("omits default fields and returns empty hash for defaults", () => {
    assert.equal(hashFromState(DEFAULTS), "");
  });

  // Round-trips non-default place, hour, shut door, seed and pauseStream flags.
  it("round trips non default world state through stateFromHash", () => {
    const original = {
      place: "look-back",
      hour: 18.5,
      doorOpen: false,
      seed: 3,
      noFloat: true,
      pauseStream: true,
    };
    const hash = hashFromState(original);
    assert.ok(hash.startsWith("#look-back&"));
    assert.deepEqual(stateFromHash(hash), original);
  });
});
