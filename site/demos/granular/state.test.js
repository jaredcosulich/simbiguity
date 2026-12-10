import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  MATERIAL,
  PRESET,
  defaultMoistureForMaterial,
  stateFromHash,
} from "./state.js";

describe("stateFromHash", () => {
  // Empty hash defaults to hourglass with null overrides.
  it("falls back to hourglass preset on empty hash", () => {
    assert.deepEqual(stateFromHash(""), {
      preset: "hourglass",
      material: null,
      moisture: null,
      steps: null,
      paused: null,
    });
  });

  // Valid preset, material, moisture, steps and paused flags parse cleanly from the URL hash.
  it("parses valid preset material moisture steps and paused parameters", () => {
    assert.deepEqual(
      stateFromHash("#preset=sand-pile&material=gravel&moisture=0.35&steps=90&paused=1"),
      {
        preset: "sand-pile",
        material: "gravel",
        moisture: 0.35,
        steps: 90,
        paused: true,
      },
    );
    assert.deepEqual(stateFromHash("#preset=beach-walk&paused=0"), {
      preset: "beach-walk",
      material: null,
      moisture: null,
      steps: null,
      paused: false,
    });
  });

  // Unknown preset or material names fall back safely, and moisture clamps to [0, 1].
  it("falls back on unknown preset or material and clamps moisture bounds", () => {
    assert.deepEqual(stateFromHash("#preset=unknown&material=lava&moisture=2.5&steps=-4"), {
      preset: "hourglass",
      material: null,
      moisture: 1.0,
      steps: null,
      paused: null,
    });
    assert.equal(stateFromHash("#moisture=-0.2").moisture, 0.0);
  });

  // Every defined preset and material key round-trips with unique ABI indices.
  it("accepts every defined preset and material key with unique ABI indices", () => {
    const presetKeys = Object.keys(PRESET);
    assert.equal(presetKeys.length, 5);
    assert.equal(new Set(Object.values(PRESET)).size, presetKeys.length);
    for (const key of presetKeys) {
      assert.equal(stateFromHash(`#preset=${key}`).preset, key);
    }
    const matKeys = Object.keys(MATERIAL);
    assert.equal(matKeys.length, 5);
    assert.equal(new Set(Object.values(MATERIAL)).size, matKeys.length);
    for (const key of matKeys) {
      assert.equal(stateFromHash(`#material=${key}`).material, key);
    }
  });
});

describe("defaultMoistureForMaterial", () => {
  // Each granular catalog material selects its natural resting moisture fraction.
  it("returns 0.25 for wet-sand 0.15 for soil and 0 for dry materials", () => {
    assert.equal(defaultMoistureForMaterial("dry-sand"), 0.0);
    assert.equal(defaultMoistureForMaterial("wet-sand"), 0.25);
    assert.equal(defaultMoistureForMaterial("gravel"), 0.0);
    assert.equal(defaultMoistureForMaterial("sugar"), 0.0);
    assert.equal(defaultMoistureForMaterial("soil"), 0.15);
  });
});
