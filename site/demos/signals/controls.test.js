import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULT_STATE } from "./state.js";
import { PRESETS, applyPreset, clampBandpassPair } from "./controls.js";

describe("applyPreset", () => {
  // Applies known presets without mutating the input state object.
  it("returns updated state copy for known presets", () => {
    const base = { ...DEFAULT_STATE };
    const buried = applyPreset(base, "preset-buried");
    assert.equal(buried.humAmp, 1.8);
    assert.equal(buried.notchOn, false);
    assert.equal(base.notchOn, true);

    const alias = applyPreset(base, "preset-alias-130");
    assert.equal(alias.toneHz, 130);
    assert.equal(alias.aliasRateHz, 200);

    const trials = applyPreset(base, "preset-trials-1");
    assert.equal(trials.numTrials, 1);

    const drift = applyPreset(base, "preset-sync-drift");
    assert.equal(drift.detuneHz, 0.55);
    assert.equal(drift.driftStrength, 1.8);
  });

  // Returns the original state untouched for an unrecognized preset id.
  it("ignores unknown preset identifiers", () => {
    const base = { ...DEFAULT_STATE };
    assert.equal(applyPreset(base, "preset-missing"), base);
    assert.ok(Object.keys(PRESETS).length >= 13);
  });
});

describe("clampBandpassPair", () => {
  // Keeps high cutoff strictly above low cutoff when dragging either slider.
  it("enforces minimum separation between low and high cutoffs", () => {
    assert.deepEqual(clampBandpassPair(20, 18, "low"), { bpLowHz: 20, bpHighHz: 22 });
    assert.deepEqual(clampBandpassPair(15, 14, "high"), { bpLowHz: 12, bpHighHz: 14 });
    assert.deepEqual(clampBandpassPair(6, 18, "low"), { bpLowHz: 6, bpHighHz: 18 });
  });
});
