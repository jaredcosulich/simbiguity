import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { SCENE_INFO, hashFromState, stateFromHash } from "./state.js";

describe("SCENE_INFO", () => {
  // All five winter presets define a title, blurb, caption, and positive speed.
  it("defines metadata for all five winter scenes", () => {
    for (const slug of ["overnight", "thaw", "pond", "steep", "warm"]) {
      const info = SCENE_INFO[slug];
      assert.ok(info.title.length > 0);
      assert.ok(info.blurb.length > 0);
      assert.ok(info.caption.length > 0);
      assert.ok(info.defaultSpeed > 0);
    }
  });
});

describe("stateFromHash", () => {
  // An empty or missing hash defaults to the overnight snowfall preset.
  it("defaults to overnight when the hash is empty", () => {
    assert.deepEqual(stateFromHash(""), {
      scene: "overnight",
      speed: SCENE_INFO.overnight.defaultSpeed,
      extraHours: 0,
      still: false,
    });
  });

  // Unknown scene slugs fall back safely to overnight while clamping negative hours.
  it("falls back to overnight on unknown scenes and clamps negative hours", () => {
    assert.deepEqual(stateFromHash("#scene=glacier&h=-12&still=1"), {
      scene: "overnight",
      speed: SCENE_INFO.overnight.defaultSpeed,
      extraHours: 0,
      still: true,
    });
  });

  // Valid scene, speed, extra hours, and still flag parse from the hash.
  it("parses valid scene speed extra hours and still parameters", () => {
    assert.deepEqual(stateFromHash("#scene=pond&speed=43200&h=48&still=1"), {
      scene: "pond",
      speed: 43200,
      extraHours: 48,
      still: true,
    });
  });
});

describe("hashFromState", () => {
  // Default overnight state serializes to an empty hash for a clean URL.
  it("returns an empty string for default overnight state", () => {
    assert.equal(hashFromState({ scene: "overnight", extraHours: 0, still: false }), "");
  });

  // Non-default scenes, extra hours, and still mode round-trip through stateFromHash.
  it("round-trips non-default state through stateFromHash", () => {
    const hash = hashFromState({ scene: "thaw", extraHours: 6, still: true });
    assert.equal(hash, "#scene=thaw&h=6&still=1");
    const parsed = stateFromHash(hash);
    assert.equal(parsed.scene, "thaw");
    assert.equal(parsed.extraHours, 6);
    assert.equal(parsed.still, true);
  });
});
