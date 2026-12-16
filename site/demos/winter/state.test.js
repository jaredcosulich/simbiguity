import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CRYSTAL_PRESETS, SCENE_INFO, hashFromState, stateFromHash } from "./state.js";

describe("SCENE_INFO", () => {
  // All six winter presets define a title, blurb, caption, and positive speed.
  it("defines metadata for all six winter scenes", () => {
    for (const slug of ["overnight", "thaw", "pond", "steep", "warm", "crystal"]) {
      const info = SCENE_INFO[slug];
      assert.ok(info.title.length > 0);
      assert.ok(info.blurb.length > 0);
      assert.ok(info.caption.length > 0);
      assert.ok(info.defaultSpeed > 0);
    }
  });
});

describe("CRYSTAL_PRESETS", () => {
  // All four crystal presets define title, blurb, label, and non-empty cloud layers.
  it("defines metadata and valid cloud layers for every crystal preset", () => {
    for (const key of ["dendrite", "plate", "two-layer", "needle"]) {
      const preset = CRYSTAL_PRESETS[key];
      assert.ok(preset.title.length > 0);
      assert.ok(preset.blurb.length > 0);
      assert.ok(preset.layers.length >= 1);
    }
    assert.equal(CRYSTAL_PRESETS["two-layer"].layers.length, 2);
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
      preset: "dendrite",
      model: "reiter",
    });
  });

  // Unknown scene slugs fall back safely to overnight while clamping negative hours.
  it("falls back to overnight on unknown scenes and clamps negative hours", () => {
    assert.deepEqual(stateFromHash("#scene=glacier&h=-12&still=1&preset=bogus&model=bogus"), {
      scene: "overnight",
      speed: SCENE_INFO.overnight.defaultSpeed,
      extraHours: 0,
      still: true,
      preset: "dendrite",
      model: "reiter",
    });
  });

  // Valid scene, speed, extra hours, and still flag parse from the hash.
  it("parses valid scene speed extra hours and still parameters", () => {
    assert.deepEqual(stateFromHash("#scene=pond&speed=43200&h=48&still=1"), {
      scene: "pond",
      speed: 43200,
      extraHours: 48,
      still: true,
      preset: "dendrite",
      model: "reiter",
    });
  });

  // Crystal scene parses preset and growth model from the URL hash.
  it("parses crystal scene preset and model parameters", () => {
    const parsed = stateFromHash("#scene=crystal&preset=two-layer&model=gravner-griffeath&still=1");
    assert.equal(parsed.scene, "crystal");
    assert.equal(parsed.preset, "two-layer");
    assert.equal(parsed.model, "gravner-griffeath");
    assert.equal(parsed.still, true);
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

  // Crystal state serializes non-default preset and model and omits defaults cleanly.
  it("round-trips crystal preset and model parameters cleanly", () => {
    const hash = hashFromState({
      scene: "crystal",
      preset: "plate",
      model: "gravner-griffeath",
      extraHours: 0,
      still: true,
    });
    assert.equal(hash, "#scene=crystal&preset=plate&model=gravner-griffeath&still=1");
    const parsed = stateFromHash(hash);
    assert.equal(parsed.scene, "crystal");
    assert.equal(parsed.preset, "plate");
    assert.equal(parsed.model, "gravner-griffeath");
    assert.equal(parsed.still, true);
  });
});
