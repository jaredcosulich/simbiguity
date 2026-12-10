import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { FLOOR, PRESET, defaultFloorForPreset, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Empty hash defaults to glass-stone with null overrides.
  it("falls back to glass-stone preset on empty hash", () => {
    assert.deepEqual(stateFromHash(""), {
      preset: "glass-stone",
      floor: null,
      height: null,
      steps: null,
      paused: null,
    });
  });

  // Valid preset, floor, height, steps and paused flags parse cleanly from the URL hash.
  it("parses valid preset floor height steps and paused parameters", () => {
    assert.deepEqual(
      stateFromHash("#preset=drop-bench&floor=oak&height=1.25&steps=40&paused=1"),
      {
        preset: "drop-bench",
        floor: "oak",
        height: 1.25,
        steps: 40,
        paused: true,
      },
    );
    assert.deepEqual(stateFromHash("#preset=window-pane&paused=0"), {
      preset: "window-pane",
      floor: null,
      height: null,
      steps: null,
      paused: false,
    });
  });

  // Unknown preset or floor names fall back safely, and height clamps to slider bounds.
  it("falls back on unknown preset or floor and clamps height bounds", () => {
    assert.deepEqual(stateFromHash("#preset=unknown&floor=lava&height=9.0&steps=-3"), {
      preset: "glass-stone",
      floor: null,
      height: 2.5,
      steps: null,
      paused: null,
    });
    assert.equal(stateFromHash("#height=0.01").height, 0.15);
  });

  // Every defined preset and floor key round-trips with unique ABI indices.
  it("accepts every defined preset and floor key with unique ABI indices", () => {
    const presetKeys = Object.keys(PRESET);
    assert.equal(presetKeys.length, 5);
    assert.equal(new Set(Object.values(PRESET)).size, presetKeys.length);
    for (const key of presetKeys) {
      assert.equal(stateFromHash(`#preset=${key}`).preset, key);
    }
    const floorKeys = Object.keys(FLOOR);
    assert.equal(floorKeys.length, 3);
    assert.equal(new Set(Object.values(FLOOR)).size, floorKeys.length);
    for (const key of floorKeys) {
      assert.equal(stateFromHash(`#floor=${key}`).floor, key);
    }
  });
});

describe("defaultFloorForPreset", () => {
  // Each preset selects its physically matched default floor surface.
  it("returns carpet for glass-carpet oak for porcelain-heights and stone otherwise", () => {
    assert.equal(defaultFloorForPreset("glass-stone"), "stone");
    assert.equal(defaultFloorForPreset("glass-carpet"), "carpet");
    assert.equal(defaultFloorForPreset("porcelain-heights"), "oak");
    assert.equal(defaultFloorForPreset("window-pane"), "stone");
    assert.equal(defaultFloorForPreset("drop-bench"), "stone");
  });
});
