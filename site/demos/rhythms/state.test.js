import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  PANELS,
  PRESETS,
  defaultState,
  describeCortexRegime,
  describePairRegime,
  fireflyGlow,
  formatHash,
  parseHash,
} from "./state.js";

describe("defaultState", () => {
  // Returns synchronised fireflies state when called with no preset or unknown id.
  it("falls back to synchronised preset for missing or unknown id", () => {
    const def = defaultState();
    assert.equal(def.panel, "fireflies");
    assert.equal(def.preset, "synchronised");
    assert.equal(def.k, 2.4);
    assert.equal(def.frozen, false);

    const unknown = defaultState("does-not-exist");
    assert.deepEqual(unknown, def);
  });

  // Preserves preset-specific parameters across fireflies, pair, and cortex panels.
  it("populates panel-specific parameters for every named preset", () => {
    assert.equal(PANELS.length, 3);
    for (const [id, preset] of Object.entries(PRESETS)) {
      const st = defaultState(id);
      assert.equal(st.panel, preset.panel);
      assert.equal(st.preset, id);
    }
    const anti = defaultState("locked-anti-phase");
    assert.equal(anti.antiPhase, true);
    assert.equal(anti.pairK, 1.2);
    const open = defaultState("eyes-open");
    assert.equal(open.panel, "cortex");
    assert.equal(open.input, 600);
  });
});

describe("parseHash and formatHash", () => {
  // Parses empty or whitespace hashes to the default synchronised fireflies state.
  it("returns default synchronised state for empty hash", () => {
    assert.deepEqual(parseHash(""), defaultState("synchronised"));
    assert.deepEqual(parseHash("#"), defaultState("synchronised"));
  });

  // Chooses panel defaults and clamps out-of-range numeric parameters cleanly.
  it("parses panel parameters and clamps out-of-range values", () => {
    const ff = parseHash("#panel=fireflies&k=99&gamma=-2&seed=0&t=12.5");
    assert.equal(ff.panel, "fireflies");
    assert.equal(ff.k, 4.0);
    assert.equal(ff.gamma, 0.1);
    assert.equal(ff.seed, 1);
    assert.equal(ff.t, 12.5);
    assert.equal(ff.frozen, true);

    const lowK = parseHash("#panel=fireflies&k=0.4");
    assert.equal(lowK.preset, "incoherent");
    assert.equal(lowK.k, 0.4);

    const pair = parseHash("#panel=pair&k=8&dw=-9&antiPhase=true");
    assert.equal(pair.panel, "pair");
    assert.equal(pair.pairK, 2.5);
    assert.equal(pair.dw, -1.5);
    assert.equal(pair.antiPhase, true);

    const cortex = parseHash("#panel=cortex&input=999");
    assert.equal(cortex.panel, "cortex");
    assert.equal(cortex.input, 700);
  });

  // Ignores non-finite numbers and unknown panel names gracefully.
  it("ignores malformed numeric values and invalid panel names", () => {
    const st = parseHash("#panel=unknown&k=abc&gamma=NaN&dw=Infinity&input=bad&t=oops");
    assert.equal(st.panel, "fireflies");
    assert.equal(st.k, 2.4);
    assert.equal(st.gamma, 0.5);
    assert.equal(st.frozen, true);
  });

  // Round-trips modified states across all three panels through formatHash and parseHash.
  it("round-trips customized states for fireflies pair and cortex panels", () => {
    const ff = { ...defaultState("synchronised"), k: 1.85, gamma: 0.75, frozen: true, t: 10.0 };
    const ffBack = parseHash(formatHash(ff));
    assert.equal(ffBack.k, 1.85);
    assert.equal(ffBack.gamma, 0.75);
    assert.equal(ffBack.t, 10.0);
    assert.equal(ffBack.frozen, true);

    const pair = { ...defaultState("locked-in-phase"), pairK: 0.85, dw: -0.35, antiPhase: true };
    const pairBack = parseHash(formatHash(pair));
    assert.equal(pairBack.panel, "pair");
    assert.equal(pairBack.pairK, 0.85);
    assert.equal(pairBack.dw, -0.35);
    assert.equal(pairBack.antiPhase, true);

    const cortex = { ...defaultState("alpha"), input: 350 };
    const cortexBack = parseHash(formatHash(cortex));
    assert.equal(cortexBack.panel, "cortex");
    assert.equal(cortexBack.input, 350);
  });
});

describe("fireflyGlow", () => {
  // Peaks at 1 at phase 0, drops to 0 at phase pi, and stays bounded in 0 to 1.
  it("peaks at phase zero and vanishes in anti-phase", () => {
    assert.equal(fireflyGlow(0), 1);
    assert.ok(fireflyGlow(Math.PI) < 1e-12);
    assert.ok(fireflyGlow(Math.PI * 0.5) > 0 && fireflyGlow(Math.PI * 0.5) < 0.1);
    assert.ok(Math.abs(fireflyGlow(2 * Math.PI) - 1) < 1e-12);
  });
});

describe("describePairRegime and describeCortexRegime", () => {
  // Reports beating, in-phase lock, and anti-phase lock labels accurately.
  it("describes beating in-phase and anti-phase pair regimes", () => {
    assert.match(describePairRegime({ isLocked: false }, false), /Beating/);
    assert.match(describePairRegime({ isLocked: true }, false), /Locked in phase/);
    assert.match(describePairRegime({ isLocked: true }, true), /opposition/);
  });

  // Classifies alpha-blocked, alpha rhythm, slow spike-wave, and other active bands.
  it("describes alpha blocked alpha rhythm slow wave and active cortex regimes", () => {
    assert.match(
      describeCortexRegime({ peakToPeakMv: 1.5, alphaBandShare: 0.47, peakFreqHz: 10.5 }),
      /Alpha blocked/,
    );
    assert.match(
      describeCortexRegime({ peakToPeakMv: 6.2, alphaBandShare: 0.88, peakFreqHz: 10.7 }),
      /Alpha rhythm/,
    );
    assert.match(
      describeCortexRegime({ peakToPeakMv: 8.0, alphaBandShare: 0.7, peakFreqHz: 3.2 }),
      /Slow spike-wave/,
    );
    assert.match(
      describeCortexRegime({ peakToPeakMv: 5.0, alphaBandShare: 0.72, peakFreqHz: 16.4 }),
      /16\.4 Hz/,
    );
  });
});
