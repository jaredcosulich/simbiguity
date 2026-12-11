import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyPreset,
  axonDtForTemp,
  axonDurationForState,
  defaultState,
  formatHash,
  parseHash,
  PRESETS,
} from "./state.js";

describe("neurons demo state", () => {
  // Default state starts on the suprathreshold Hodgkin-Huxley membrane panel.
  it("provides sensible defaults and parses curated presets", () => {
    const s = defaultState();
    assert.equal(s.panel, "membrane");
    assert.equal(s.preset, "suprathreshold");
    assert.equal(s.currentUa, 15.0);

    const helm = parseHash("#panel=axon&preset=helmholtz");
    assert.equal(helm.panel, "axon");
    assert.equal(helm.preset, "helmholtz");
    assert.equal(helm.diameterUm, 476.0);
    assert.equal(helm.axonTempC, 18.5);
    assert.equal(helm.showHelmholtz, true);

    const myel = parseHash("#panel=axon&preset=myelinated");
    assert.equal(myel.myelin, true);
    assert.equal(myel.diameterUm, 10.0);

    const osc = parseHash("#panel=network&preset=oscillator&inhibition=3.25");
    assert.equal(osc.panel, "network");
    assert.equal(osc.inhibitionG, 3.25);
  });

  // Round-tripping custom overrides through formatHash -> parseHash preserves state.
  it("round-trips state cleanly through URL hash", () => {
    const s = applyPreset(defaultState(), "cold-axon");
    s.stimEnd = 1;
    s.axonTempC = 10.5;
    const hash = formatHash(s);
    const parsed = parseHash(hash);
    assert.equal(parsed.panel, "axon");
    assert.equal(parsed.preset, "cold-axon");
    assert.equal(parsed.stimEnd, 1);
    assert.equal(parsed.axonTempC, 10.5);
  });

  // Choosing a panel with a mismatched preset falls back to that panel's default preset.
  it("reconciles mismatched panel and preset parameters", () => {
    const parsed = parseHash("#panel=network&preset=rest");
    assert.equal(parsed.panel, "network");
    assert.equal(parsed.preset, "oscillator");
    assert.ok(PRESETS[parsed.preset]);
  });

  // Time step shrinks as temperature rises to respect the Q10 stability ceiling.
  it("scales axon dt and duration by temperature and myelination", () => {
    assert.ok(axonDtForTemp(22.0) < axonDtForTemp(6.3));
    const cold = applyPreset(defaultState(), "cold-axon");
    const warm = applyPreset(defaultState(), "warm-axon");
    assert.ok(axonDurationForState(cold) > axonDurationForState(warm));
  });
});
