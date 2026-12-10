// readouts.js — Pure DOM-free readout, banner, and insight formatters for the Signals demo.

export function formatFilterStats(summary) {
  return {
    peak: `${summary.filteredPeakHz.toFixed(1)} Hz`,
    corr: `${summary.corrRaw.toFixed(2)} → ${summary.corrFiltered.toFixed(2)}`,
    humPower: `${summary.rawHumPower.toFixed(2)} → ${summary.filteredHumPower.toFixed(3)}`,
    alphaPower: `${summary.rawAlphaPower.toFixed(2)} → ${summary.filteredAlphaPower.toFixed(2)}`,
  };
}

export function filterInsightText(summary, state) {
  const pipelineParts = [];
  if (state.notchOn) pipelineParts.push(`50 Hz notch (Q=${state.notchQ})`);
  if (state.bandpassOn) {
    pipelineParts.push(`${state.bpLowHz}–${state.bpHighHz} Hz Butterworth band-pass`);
  }
  if (state.zeroPhase && pipelineParts.length) pipelineParts.push("zero-phase filtfilt");
  if (state.robustScaleOn) pipelineParts.push("UBM robust median/IQR scaling (±20 clip)");
  const pipeDesc = pipelineParts.length
    ? pipelineParts.join(" + ")
    : "No filtering active (raw signal)";
  return (
    `Pipeline: ${pipeDesc}. Correlation with the hidden 10 Hz rhythm moves from ` +
    `r = ${summary.corrRaw.toFixed(2)} to r = ${summary.corrFiltered.toFixed(2)}, ` +
    `while 50 Hz mains hum drops from ${summary.rawHumPower.toFixed(2)} to ` +
    `${summary.filteredHumPower.toFixed(3)} units².`
  );
}

export function aliasBannerInfo(summary) {
  const isAliased = summary.toneHz > summary.nyquistHz + 1e-6;
  if (isAliased) {
    return {
      isAliased: true,
      className: "banner banner-warn",
      text:
        `Aliased! ${summary.toneHz.toFixed(0)} Hz exceeds the ` +
        `${summary.nyquistHz.toFixed(0)} Hz Nyquist limit (fs = ${summary.rateHz.toFixed(0)} Hz) ` +
        `and folds into a ${summary.aliasHz.toFixed(0)} Hz ghost tone.`,
    };
  }
  return {
    isAliased: false,
    className: "banner banner-ok",
    text:
      `Resolved cleanly: ${summary.toneHz.toFixed(0)} Hz lies below the ` +
      `${summary.nyquistHz.toFixed(0)} Hz Nyquist limit (fs = ${summary.rateHz.toFixed(0)} Hz), ` +
      `so the sampled signal matches the true tone.`,
  };
}

export function formatAliasStats(summary) {
  return {
    tone: `${summary.toneHz.toFixed(0)} Hz`,
    nyquist: `${summary.nyquistHz.toFixed(0)} Hz`,
    alias: `${summary.aliasHz.toFixed(1)} Hz`,
    peak: `${summary.psdPeakHz.toFixed(1)} Hz`,
  };
}

export function formatEpochsStats(summary) {
  return {
    rms1: summary.singleRms.toFixed(3),
    rmsN: summary.avgRms.toFixed(3),
    theory: summary.theoreticalRms.toFixed(3),
    snr: `${summary.singleSnr.toFixed(2)} → ${summary.avgSnr.toFixed(2)}`,
  };
}

export function epochsInsightText(summary) {
  return (
    `Averaging N = ${summary.numTrials} baseline-corrected trials cuts background noise RMS ` +
    `from ${summary.singleRms.toFixed(3)} to ${summary.avgRms.toFixed(3)} ` +
    `(theory σ / √${summary.numTrials} = ${summary.theoreticalRms.toFixed(3)}), ` +
    `raising the evoked peak SNR from ${summary.singleSnr.toFixed(2)}× to ` +
    `${summary.avgSnr.toFixed(2)}×.`
  );
}

export function formatSyncStats(summary) {
  return {
    plv: summary.plv.toFixed(3),
    coherence: summary.coherenceAt10Hz.toFixed(3),
    xcorr: `${summary.maxXcorr.toFixed(2)} @ ${summary.maxXcorrLagMs.toFixed(0)} ms`,
    meanDphi: `${summary.meanDphiDeg.toFixed(1)}°`,
  };
}

export function syncInsightText(summary) {
  const detail =
    summary.plv > 0.92
      ? "The instantaneous phase difference Δφ(t) clusters tightly at one angle, giving a resultant vector near unit length."
      : "Phase drift or detuning spreads Δφ(t) around the unit circle, cancelling the resultant vector and lowering PLV.";
  return (
    `PLV = ${summary.plv.toFixed(3)} and 10 Hz Welch coherence = ` +
    `${summary.coherenceAt10Hz.toFixed(3)}. ${detail}`
  );
}
