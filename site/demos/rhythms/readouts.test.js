import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatCortexReadouts,
  formatFireflyReadouts,
  formatPairReadouts,
  updateCortexReadouts,
  updateFireflyReadouts,
  updatePairReadouts,
} from "./readouts.js";

describe("formatFireflyReadouts", () => {
  // Formats order parameter, theoretical asymptote, critical coupling, and regime strings.
  it("formats synchronised and incoherent firefly readouts including null asymptote", () => {
    const sync = formatFireflyReadouts(
      { r: 0.7642, theoreticalOrder: 0.7638, criticalCoupling: 1.0, psi: Math.PI / 2 },
      2.4,
    );
    assert.equal(sync.r, "0.764");
    assert.equal(sync.rTheory, "0.764");
    assert.equal(sync.kc, "1.00");
    assert.equal(sync.psi, "90°");
    assert.match(sync.regime, /Synchronised/);

    const inc = formatFireflyReadouts(
      { r: 0.112, theoreticalOrder: null, criticalCoupling: 1.0, psi: 0 },
      0.4,
    );
    assert.equal(inc.rTheory, "—");
    assert.match(inc.regime, /Incoherent/);
  });

  // Formats finite Gaussian theoretical asymptotes and renders non-finite values as an em dash.
  it("formats Gaussian theoretical order and non-finite fallbacks", () => {
    const k10 = formatFireflyReadouts(
      { r: 0.7172, theoreticalOrder: 0.715174, criticalCoupling: 0.797885, psi: 0 },
      1.0,
    );
    assert.equal(k10.r, "0.717");
    assert.equal(k10.rTheory, "0.715");
    assert.equal(k10.kc, "0.80");
    assert.match(k10.regime, /Synchronised/);

    const k15 = formatFireflyReadouts(
      { r: 0.92515, theoreticalOrder: 0.925182, criticalCoupling: 0.797885, psi: 0 },
      1.5,
    );
    assert.equal(k15.rTheory, "0.925");

    const sub = formatFireflyReadouts(
      { r: 0.038, theoreticalOrder: 0.0, criticalCoupling: 0.797885, psi: 0 },
      0.6,
    );
    assert.equal(sub.rTheory, "0.000");
    assert.match(sub.regime, /Incoherent/);

    for (const bad of [Number.NaN, Number.POSITIVE_INFINITY, undefined]) {
      const out = formatFireflyReadouts(
        { r: 0.5, theoreticalOrder: bad, criticalCoupling: 0.8, psi: 0 },
        1.0,
      );
      assert.equal(out.rTheory, "—");
    }
  });
});

describe("formatPairReadouts", () => {
  // Formats locked phase target, beat period, uncoupled fallback, and lock margin ratio.
  it("formats locked beating and uncoupled pair metrics", () => {
    const locked = formatPairReadouts(
      { isLocked: true, phi: Math.PI / 6, lockedPhase: Math.PI / 6, beatPeriod: null },
      { pairK: 1.0, dw: 0.5, antiPhase: false },
    );
    assert.match(locked.regime, /Locked in phase/);
    assert.match(locked.phi, /30\.0°/);
    assert.match(locked.target, /30\.0°/);
    assert.equal(locked.ratio, "2.00×");

    const beating = formatPairReadouts(
      { isLocked: false, phi: 0.0, lockedPhase: null, beatPeriod: 15.708 },
      { pairK: 0.3, dw: 0.5, antiPhase: false },
    );
    assert.match(beating.target, /Beat T = 15\.71 s/);
    assert.equal(beating.ratio, "0.60×");

    const identical = formatPairReadouts(
      { isLocked: false, phi: 0.0, lockedPhase: null, beatPeriod: null },
      { pairK: 0.0, dw: 0.0, antiPhase: false },
    );
    assert.equal(identical.target, "Uncoupled");
    assert.match(identical.ratio, /identical/);
  });
});

describe("formatCortexReadouts", () => {
  // Formats peak frequency, alpha band percentage, amplitude, and regime description.
  it("formats alpha and alpha-blocked cortex metrics", () => {
    const alpha = formatCortexReadouts({
      peakFreqHz: 10.74,
      alphaBandShare: 0.91,
      peakToPeakMv: 6.42,
    });
    assert.equal(alpha.peakHz, "10.7 Hz");
    assert.equal(alpha.alphaShare, "91%");
    assert.equal(alpha.amp, "6.42 mV");
    assert.match(alpha.regime, /Alpha rhythm/);
  });
});

describe("updateReadoutDomWriters", () => {
  // Writes formatted strings to all readout DOM slots via the injected byId lookup.
  it("populates firefly pair and cortex readout elements", () => {
    const els = new Map();
    const byId = (id) => {
      if (!els.has(id)) els.set(id, { textContent: "" });
      return els.get(id);
    };

    updateFireflyReadouts(
      { r: 0.8, theoreticalOrder: 0.76, criticalCoupling: 1.0, psi: 0 },
      2.4,
      byId,
    );
    assert.equal(els.get("ro-r").textContent, "0.800");
    assert.equal(els.get("ro-kc").textContent, "1.00");

    updatePairReadouts(
      { isLocked: true, phi: 0.5236, lockedPhase: 0.5236, beatPeriod: null },
      { pairK: 1.0, dw: 0.5, antiPhase: false },
      byId,
    );
    assert.match(els.get("ro-pair-regime").textContent, /Locked/);

    updateCortexReadouts(
      { peakFreqHz: 10.7, alphaBandShare: 0.89, peakToPeakMv: 6.2 },
      byId,
    );
    assert.equal(els.get("ro-peak-hz").textContent, "10.7 Hz");
  });
});
