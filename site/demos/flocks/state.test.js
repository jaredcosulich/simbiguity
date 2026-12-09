import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  defaultSceneState,
  hashFromState,
  SCENE_META,
  SCENE_SLUGS,
  stateFromHash,
} from "./state.js";

describe("defaultSceneState", () => {
  // Murmuration defaults include non-zero wind, default noise and warmup steps.
  it("builds murmuration defaults with wind and warmup", () => {
    assert.deepEqual(defaultSceneState("murmuration"), {
      scene: "murmuration",
      still: false,
      noise: SCENE_META.murmuration.defaultNoise,
      warmup: SCENE_META.murmuration.warmupSteps,
      count: 0,
      wind: SCENE_META.murmuration.defaultWind,
    });
  });

  // Unknown or missing slugs fall back safely to murmuration.
  it("falls back to murmuration for unknown slugs", () => {
    assert.equal(defaultSceneState("unknown").scene, "murmuration");
    assert.equal(defaultSceneState(null).scene, "murmuration");
    assert.equal(defaultSceneState("").scene, "murmuration");
  });

  // Every registered scene slug has complete metadata strings and numeric defaults.
  it("defines valid metadata for every scene slug", () => {
    for (const slug of SCENE_SLUGS) {
      const m = SCENE_META[slug];
      assert.ok(m.title.length > 0);
      assert.ok(m.blurb.length > 0);
      assert.ok(m.hint.length > 0);
      assert.ok(m.predLabel.length > 0);
      assert.ok(m.secondLegend.length > 0);
      assert.ok(Number.isFinite(m.warmupSteps) && m.warmupSteps >= 0);
      assert.ok(Number.isFinite(m.defaultNoise) && m.defaultNoise >= 0);
    }
  });
});

describe("stateFromHash", () => {
  // Empty hash produces default murmuration state with animation running.
  it("reads an empty hash as default murmuration", () => {
    const s = stateFromHash("");
    assert.equal(s.scene, "murmuration");
    assert.equal(s.still, false);
    assert.equal(s.count, 0);
    assert.equal(s.wind, 0.45);
  });

  // Explicit scene, still, noise, steps and count query fields are parsed accurately.
  it("parses explicit scene still noise steps and count", () => {
    const s = stateFromHash("#scene=vicsek&still=1&noise=1.25&steps=500&count=250");
    assert.deepEqual(s, {
      scene: "vicsek",
      still: true,
      noise: 1.25,
      warmup: 500,
      count: 250,
      wind: 0,
    });
  });

  // Out-of-range numeric values are clamped and malformed values fall back to defaults.
  it("clamps numeric extremes and ignores malformed values", () => {
    const clamped = stateFromHash("#scene=sardines&noise=99&steps=99999&count=99999");
    assert.equal(clamped.noise, 6.283);
    assert.equal(clamped.warmup, 2400);
    assert.equal(clamped.count, 8000);

    const invalid = stateFromHash("#scene=bogus&noise=abc&steps=&count=-20");
    assert.equal(invalid.scene, "murmuration");
    assert.equal(invalid.noise, SCENE_META.murmuration.defaultNoise);
    assert.equal(invalid.warmup, SCENE_META.murmuration.warmupSteps);
    assert.equal(invalid.count, 0);
  });
});

describe("hashFromState", () => {
  // Vicsek hashes include fixed-precision noise and preserve still flag when set.
  it("serializes vicsek noise and still flag", () => {
    assert.equal(
      hashFromState({ scene: "vicsek", noise: 0.4, still: true }),
      "#scene=vicsek&noise=0.40&still=1",
    );
  });

  // Non-Vicsek hashes omit noise and round-trip scene and still cleanly.
  it("omits noise for non vicsek scenes and round trips", () => {
    const hash = hashFromState({ scene: "sardines", noise: 0.08, still: false });
    assert.equal(hash, "#scene=sardines");
    assert.equal(stateFromHash(hash).scene, "sardines");
    assert.equal(stateFromHash(hash).still, false);
  });
});
