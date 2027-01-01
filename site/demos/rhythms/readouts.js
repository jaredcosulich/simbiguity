// Pure readout formatters and DOM writers for the Rhythms demo.

import { describeCortexRegime, describePairRegime } from "./state.js";

/**
 * Formats Kuramoto firefly order-parameter metrics into display strings,
 * showing the analytical asymptote `r∞` for both Lorentzian and Gaussian
 * networks whenever a finite `theoreticalOrder` is present.
 */
export function formatFireflyReadouts(snap, coupling) {
  return {
    r: snap.r.toFixed(3),
    rTheory: Number.isFinite(snap.theoreticalOrder) ? snap.theoreticalOrder.toFixed(3) : "—",
    kc: snap.criticalCoupling.toFixed(2),
    psi: `${((snap.psi * 180) / Math.PI).toFixed(0)}°`,
    regime:
      coupling > snap.criticalCoupling ? "Synchronised (K > K_c)" : "Incoherent (K ≤ K_c)",
  };
}

/** Formats two-oscillator Adler pair metrics into display strings. */
export function formatPairReadouts(snap, state) {
  const deg = (snap.phi * 180) / Math.PI;
  const dwAbs = Math.abs(state.dw);
  return {
    regime: describePairRegime(snap, state.antiPhase),
    phi: `${deg.toFixed(1)}° (${snap.phi.toFixed(3)} rad)`,
    target:
      snap.lockedPhase !== null
        ? `${((snap.lockedPhase * 180) / Math.PI).toFixed(1)}° (${snap.lockedPhase.toFixed(3)} rad)`
        : snap.beatPeriod !== null
          ? `Beat T = ${snap.beatPeriod.toFixed(2)} s`
          : "Uncoupled",
    ratio: dwAbs > 1e-6 ? `${(state.pairK / dwAbs).toFixed(2)}×` : "∞ (identical)",
  };
}

/** Formats Jansen–Rit cortical column EEG/PSD metrics into display strings. */
export function formatCortexReadouts(snap) {
  return {
    peakHz: `${snap.peakFreqHz.toFixed(1)} Hz`,
    alphaShare: `${(snap.alphaBandShare * 100).toFixed(0)}%`,
    amp: `${snap.peakToPeakMv.toFixed(2)} mV`,
    regime: describeCortexRegime(snap),
  };
}

/** Writes formatted firefly readouts into the DOM. */
export function updateFireflyReadouts(snap, coupling, byId = (id) => document.getElementById(id)) {
  const f = formatFireflyReadouts(snap, coupling);
  byId("ro-r").textContent = f.r;
  byId("ro-r-theory").textContent = f.rTheory;
  byId("ro-kc").textContent = f.kc;
  byId("ro-psi").textContent = f.psi;
  byId("ro-ff-state").textContent = f.regime;
}

/** Writes formatted two-metronome readouts into the DOM. */
export function updatePairReadouts(snap, state, byId = (id) => document.getElementById(id)) {
  const f = formatPairReadouts(snap, state);
  byId("ro-pair-regime").textContent = f.regime;
  byId("ro-pair-phi").textContent = f.phi;
  byId("ro-pair-target").textContent = f.target;
  byId("ro-pair-ratio").textContent = f.ratio;
}

/** Writes formatted cortex EEG readouts into the DOM. */
export function updateCortexReadouts(snap, byId = (id) => document.getElementById(id)) {
  const f = formatCortexReadouts(snap);
  byId("ro-peak-hz").textContent = f.peakHz;
  byId("ro-alpha-share").textContent = f.alphaShare;
  byId("ro-eeg-amp").textContent = f.amp;
  byId("ro-cortex-regime").textContent = f.regime;
}
