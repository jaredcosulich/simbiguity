import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULT_STATE, VALID_VIEWS, parseHash, serializeHash } from "./state.js";

describe("parseHash", () => {
  // Returns default state for empty or unknown hash values.
  it("returns default state on empty or invalid hash", () => {
    assert.deepEqual(parseHash(""), { ...DEFAULT_STATE });
    assert.deepEqual(parseHash("#view=unknown&hum=notanumber"), { ...DEFAULT_STATE });
  });

  // Parses filter parameters including booleans and clamps out-of-range values.
  it("parses and clamps filter parameters and bandpass order", () => {
    const s = parseHash("#view=filter&hum=99&noise=-2&notch=0&bandpass=true&bpLow=25&bpHigh=12&zeroPhase=0&robust=1");
    assert.equal(s.view, "filter");
    assert.equal(s.humAmp, 3.0);
    assert.equal(s.noiseAmp, 0);
    assert.equal(s.notchOn, false);
    assert.equal(s.bandpassOn, true);
    assert.equal(s.bpLowHz, 25);
    assert.equal(s.bpHighHz, 27);
    assert.equal(s.zeroPhase, false);
    assert.equal(s.robustScaleOn, true);
  });

  // Routes view-specific rate and noise parameters for aliasing, epochs, and sync views.
  it("routes view-specific parameters across aliasing epochs and sync", () => {
    const a = parseHash("#view=aliasing&tone=130&rate=200");
    assert.equal(a.view, "aliasing");
    assert.equal(a.toneHz, 130);
    assert.equal(a.aliasRateHz, 200);

    const e = parseHash("#view=epochs&trials=100&noise=2.5&seed=77");
    assert.equal(e.numTrials, 100);
    assert.equal(e.epochNoise, 2.5);
    assert.equal(e.seed, 77);

    const sy = parseHash("#view=sync&detune=0.55&phase=-90&drift=1.8&noise=0.4");
    assert.equal(sy.detuneHz, 0.55);
    assert.equal(sy.phaseOffsetDeg, -90);
    assert.equal(sy.driftStrength, 1.8);
    assert.equal(sy.syncNoise, 0.4);
  });
});

describe("serializeHash", () => {
  // Round-trips every valid demo view through serializeHash and parseHash.
  it("round-trips all four views losslessly", () => {
    for (const view of VALID_VIEWS) {
      const initial = { ...DEFAULT_STATE, view };
      const hash = serializeHash(initial);
      const parsed = parseHash(hash);
      assert.equal(parsed.view, view);
    }
    const custom = {
      ...DEFAULT_STATE,
      view: "filter",
      humAmp: 1.8,
      noiseAmp: 1.4,
      notchOn: true,
      bandpassOn: true,
      bpLowHz: 1,
      bpHighHz: 40,
      zeroPhase: false,
      robustScaleOn: true,
    };
    const roundTripped = parseHash(serializeHash(custom));
    assert.equal(roundTripped.bpLowHz, 1);
    assert.equal(roundTripped.bpHighHz, 40);
    assert.equal(roundTripped.zeroPhase, false);
    assert.equal(roundTripped.robustScaleOn, true);
  });
});
