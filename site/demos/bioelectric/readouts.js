/**
 * Pure readout, insight, and diagnostic banner formatters for the Bioelectric
 * Engine demo. DOM-free so every formatting path is unit-testable in Node.
 */

export function classifyAxis(deg) {
  if (deg < -30) return "Left axis deviation";
  if (deg <= 90) return "Normal axis";
  return "Right axis deviation";
}

export function headInsightText(state, megZero) {
  if (state.depth === 0) {
    return "At the centre of a sphere, p × r₀ = 0 for every orientation: EEG still sees a clean dipole across the scalp, while MEG sees exactly 0 fT.";
  }
  if (megZero) {
    return "A purely radial dipole (0°) produces zero external magnetic field by Sarvas (1987) — volume currents cancel the primary field completely. EEG still records a strong monopole-like peak directly above it.";
  }
  if (state.model === "shells") {
    return "In the 4-shell head, the resistive skull (σ ≈ 0.0042 S/m, ~1/80 of brain) attenuates and smears the EEG map, whereas MEG passes through the skull unattenuated.";
  }
  if (state.model === "sphere") {
    return "Homogeneous sphere (Brody closed form): enclosing the brain in insulating air amplifies surface EEG potentials (3× at the centre compared to an infinite medium).";
  }
  return "Infinite homogeneous medium: V = p·r̂ / (4πσr²), with no boundary amplification or skull smearing.";
}

export function einthovenBanner(state, peak) {
  const residual = peak.einthovenResidual;
  if (Math.abs(residual) > 1e-4) {
    return {
      className: "banner banner-error",
      text: `Mislabelled ECG caught by Einthoven's law! I + III − II = ${residual.toFixed(3)} mV (must be 0.000 mV).`,
    };
  }
  if (state.swap === "ra-la") {
    return {
      className: "banner banner-warn",
      text: `LA ↔ RA arm swap: Lead I is inverted by exactly −1× (${peak.leadI.toFixed(3)} mV), Leads II & III swapped, and Einthoven's law still sums to 0.000 mV — apparent axis jumps to ${peak.estimatedAxisDeg.toFixed(0)}°.`,
    };
  }
  if (state.swap !== "none") {
    return {
      className: "banner banner-warn",
      text: `Electrode swap (${state.swap.toUpperCase()}): Einthoven's law holds (0.000 mV), but apparent electrical axis shifts from ${Math.round(state.axis)}° to ${peak.estimatedAxisDeg.toFixed(0)}°.`,
    };
  }
  return {
    className: "banner banner-ok",
    text: `Einthoven's law holds: Lead I + Lead III − Lead II = ${residual.toFixed(6)} mV (true axis ${Math.round(state.axis)}°).`,
  };
}

export function formatHeadStats(summary, megZero) {
  return {
    eegRange: `${summary.eegMinUv.toFixed(2)} to +${summary.eegMaxUv.toFixed(2)} µV`,
    megPeak: megZero ? "0.00 fT (silent)" : `±${summary.megMaxAbsFt.toFixed(1)} fT`,
    radialPct: `${Math.round(summary.radialFraction * 100)}% radial`,
    dipoleDepth: `${summary.dipoleRadiusMm.toFixed(0)} mm from centre`,
  };
}

export function formatHeartStats(peak) {
  return {
    leadI: `${peak.leadI.toFixed(3)} mV`,
    leadII: `${peak.leadII.toFixed(3)} mV`,
    leadIII: `${peak.leadIII.toFixed(3)} mV`,
    apparentAxis: `${peak.estimatedAxisDeg.toFixed(0)}° (${classifyAxis(peak.estimatedAxisDeg)})`,
  };
}

export function formatSilentStats(summary) {
  return {
    maxDiff: `${summary.maxSensorDiffUv.toExponential(2)} µV`,
    normA: `${summary.trueNormNam.toFixed(1)} nA·m`,
    normB: `${summary.combinedNormNam.toFixed(1)} nA·m`,
    mneErr: `${summary.mneLocErrorMm.toFixed(1)} mm`,
  };
}
