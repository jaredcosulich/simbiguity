import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { PRESET, defaultPausedForPreset, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Empty hash defaults to the bouncing rubber ball with no forced pause state.
  it("falls back to ball preset on empty hash", () => {
    assert.deepEqual(stateFromHash(""), { preset: "ball", paused: null });
  });

  // Valid preset and paused=1 parse cleanly from the URL hash.
  it("parses valid preset and paused flag", () => {
    assert.deepEqual(stateFromHash("#preset=ball-impact&paused=1"), {
      preset: "ball-impact",
      paused: true,
    });
    assert.deepEqual(stateFromHash("#preset=wire&paused=0"), {
      preset: "wire",
      paused: false,
    });
  });

  // Unknown preset names fall back to ball without throwing.
  it("falls back to ball on unknown preset name", () => {
    assert.deepEqual(stateFromHash("#preset=nope"), {
      preset: "ball",
      paused: null,
    });
  });

  // Every defined preset key round-trips through stateFromHash and maps to a unique ABI index.
  it("accepts every defined preset key with unique ABI indices", () => {
    const keys = Object.keys(PRESET);
    const values = Object.values(PRESET);
    assert.equal(keys.length, 6);
    assert.equal(new Set(values).size, keys.length);
    for (const key of keys) {
      assert.equal(stateFromHash(`#preset=${key}`).preset, key);
    }
  });
});

describe("defaultPausedForPreset", () => {
  // Frozen showcase moments start paused while live motion presets start running.
  it("marks showcase moments as paused and live scenes as running", () => {
    assert.equal(defaultPausedForPreset("ball-impact"), true);
    assert.equal(defaultPausedForPreset("cushion"), true);
    assert.equal(defaultPausedForPreset("wire"), true);
    assert.equal(defaultPausedForPreset("shelf"), true);
    assert.equal(defaultPausedForPreset("ball"), false);
    assert.equal(defaultPausedForPreset("cushion-recover"), false);
  });
});
