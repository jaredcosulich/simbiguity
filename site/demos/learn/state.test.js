import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyPreset,
  clamp,
  defaultState,
  formatHash,
  PANELS,
  parseHash,
  PRESETS,
} from "./state.js";

describe("learn state", () => {
  // Returns the clean-probes panel as the initial default state.
  it("builds default state on the clean-probes preset", () => {
    const s = defaultState();
    assert.equal(s.panel, "probes");
    assert.equal(s.preset, "clean-probes");
    assert.equal(s.taskMode, 0);
    assert.ok(PANELS.includes(s.panel));
    assert.ok(PRESETS[s.preset]);
  });

  // Applies every curated preset and leaves unknown preset IDs unchanged.
  it("applies curated presets and ignores unknown keys", () => {
    const base = defaultState();
    const local = applyPreset(base, "local-token");
    assert.equal(local.panel, "probes");
    assert.equal(local.taskMode, 1);

    const overfit = applyPreset(local, "overfitting");
    assert.equal(overfit.panel, "overfit");
    assert.equal(overfit.features, 50);
    assert.equal(overfit.examples, 20);
    assert.equal(overfit.ridge, 0);

    const masked = applyPreset(overfit, "masked-restore");
    assert.equal(masked.panel, "masked");
    assert.equal(masked.maskRatio, 0.75);
    assert.equal(masked.rvqLevels, 4);

    const unchanged = applyPreset(masked, "does-not-exist");
    assert.deepEqual(unchanged, masked);
  });

  // Parses URL hashes into clamped state and round-trips through formatHash.
  it("parses and formats url hashes with clamping", () => {
    const s = parseHash("#panel=overfit&preset=overfitting&features=999&examples=4&ridge=1.25&seed=77");
    assert.equal(s.panel, "overfit");
    assert.equal(s.features, 60);
    assert.equal(s.examples, 10);
    assert.equal(s.ridge, 1.25);
    assert.equal(s.seed, 77);

    const hash = formatHash(s);
    const reparsed = parseHash(hash);
    assert.deepEqual(reparsed, s);
  });

  // Falls back to the matching panel default preset when panel and preset disagree.
  it("reconciles mismatched panel and preset parameters", () => {
    const s = parseHash("#panel=scaling&preset=overfitting");
    assert.equal(s.panel, "scaling");
    assert.equal(s.preset, "scaling-law");
    assert.equal(clamp("not-a-number", 0, 10, 5), 5);
    assert.equal(clamp(-3, 0, 10, 5), 0);
  });
});
