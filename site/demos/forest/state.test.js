import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, PRESET_DEFAULTS, stateFromHash, VALID_PRESETS, VALID_VIEWS } from "./state.js";

describe("stateFromHash", () => {
  // Returns succession preset defaults when given an empty or missing hash.
  it("returns default succession state for empty hash", () => {
    const s = stateFromHash("");
    assert.deepEqual(s, {
      preset: "succession",
      year: PRESET_DEFAULTS.succession.year,
      seed: 42,
      view: "iso",
    });
    assert.deepEqual(stateFromHash(null), s);
  });

  // Parses valid preset, year, seed, and view parameters from a hash string.
  it("parses valid preset year seed and view parameters", () => {
    const s = stateFromHash("#preset=storm-gap&year=240&seed=99&view=top");
    assert.deepEqual(s, { preset: "storm-gap", year: 240, seed: 99, view: "top" });
  });

  // Clamps out-of-range years and rejects unknown presets, views, and negative seeds.
  it("clamps out of range values and ignores invalid preset or view", () => {
    const s = stateFromHash("#preset=unknown&year=9999&seed=-5&view=side");
    assert.equal(s.preset, "succession");
    assert.equal(s.year, 500);
    assert.equal(s.seed, 42);
    assert.equal(s.view, "iso");

    const low = stateFromHash("#preset=plantation&year=-12");
    assert.equal(low.preset, "plantation");
    assert.equal(low.year, 0);
  });
});

describe("hashFromState", () => {
  // Serializes state cleanly while omitting default iso view and default seed 42.
  it("omits default view and default seed when serializing", () => {
    assert.equal(
      hashFromState({ preset: "succession", year: 300, seed: 42, view: "iso" }),
      "#preset=succession&year=300",
    );
  });

  // Round-trips non-default view and seed through hashFromState and stateFromHash.
  it("round trips non default view and seed cleanly", () => {
    const input = { preset: "plantation", year: 90, seed: 777, view: "top" };
    const hash = hashFromState(input);
    assert.equal(hash, "#preset=plantation&year=90&view=top&seed=777");
    assert.deepEqual(stateFromHash(hash), input);
    assert.equal(VALID_PRESETS.length, 3);
    assert.equal(VALID_VIEWS.length, 2);
  });
});
