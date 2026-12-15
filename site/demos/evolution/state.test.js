import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { PRESET_INFO, defaultStateForPreset, hashFromState, stateFromHash } from "./state.js";

describe("evolution state", () => {
  // Returns preset-specific defaults and falls back cleanly on unknown slugs.
  it("returns default state for every preset and falls back for unknown slugs", () => {
    const clean = defaultStateForPreset("clean-1848");
    assert.equal(clean.preset, "clean-1848");
    assert.equal(clean.year, 1848);

    const drift = defaultStateForPreset("drift-lab");
    assert.equal(drift.n, 50);
    assert.equal(drift.predation, 0.0);

    const fallback = defaultStateForPreset("not-a-preset");
    assert.equal(fallback.preset, "clean-1848");
    assert.equal(Object.keys(PRESET_INFO).length, 5);
  });

  // Parses URL hash overrides, clamps ranges, and round-trips through hashFromState.
  it("parses and serializes URL hash state with range clamping", () => {
    const parsed = stateFromHash("#preset=cline&migration=0.25&predation=0.60&still=1&gen=15");
    assert.equal(parsed.preset, "cline");
    assert.equal(parsed.migration, 0.25);
    assert.equal(parsed.predation, 0.6);
    assert.equal(parsed.still, true);
    assert.equal(parsed.gen, 15);
    assert.equal(parsed.sootExplicit, false);
    assert.equal(parsed.yearExplicit, false);

    const hash = hashFromState(parsed);
    assert.ok(hash.includes("preset=cline"));
    assert.ok(hash.includes("migration=0.250"));
    assert.ok(hash.includes("still=1"));

    const clamped = stateFromHash("#preset=industrial-1895&soot=9.9&year=1200&n=1");
    assert.equal(clamped.soot, 1);
    assert.equal(clamped.year, 1800);
    assert.equal(clamped.n, 2);
    assert.equal(clamped.sootExplicit, true);
    assert.equal(clamped.yearExplicit, true);
  });
});
