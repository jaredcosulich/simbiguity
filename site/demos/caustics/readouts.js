import { N_WATER, PRESET_SUMMARIES } from "./state.js";

export function computeEnergyRelativeError(transmittedPower, totalFloorPower) {
  if (!Number.isFinite(transmittedPower) || transmittedPower <= 0 || !Number.isFinite(totalFloorPower)) {
    return 0;
  }
  return Math.abs(totalFloorPower - transmittedPower) / transmittedPower;
}

export function formatEnergyError(relErr) {
  if (!Number.isFinite(relErr) || relErr < 1e-12) {
    return "< 1e-12";
  }
  return relErr.toExponential(1);
}

export function formatDispersionLabel(scale = 1.0) {
  const v = Number.isFinite(scale) ? scale : 1.0;
  if (v < 0.05) return "0.0× (achromatic)";
  if (Math.abs(v - 1.0) < 0.06) return "1.0× (physical)";
  if (v >= 2.8) return `${v.toFixed(1)}× (prism)`;
  return `${v.toFixed(1)}×`;
}

export function formatControlLabels(state) {
  const disp = Number.isFinite(state.dispersion) ? state.dispersion : 1.0;
  return {
    depth: `${state.depth.toFixed(2)} m`,
    sun: `${Math.round(state.sunAltDeg)}°`,
    radius: `${state.lensRadius.toFixed(2)} m`,
    dispersion: formatDispersionLabel(disp),
    summary: PRESET_SUMMARIES[state.preset] ?? "",
    playLabel: state.playing ? "Pause" : "Play",
    playDisabled: state.preset === "still" || state.preset === "lens",
    showRadius: state.preset === "lens",
    modeHint:
      state.mode === "orbit"
        ? "Drag to orbit · Scroll to zoom · Click water to drop a ripple"
        : "Click or drag water to poke ripples · Shift+drag to orbit · Scroll to zoom",
  };
}

export function formatReadouts(metrics, lensRadius, nWater = N_WATER) {
  const relErr = Number.isFinite(metrics.maxChannelEnergyError)
    ? metrics.maxChannelEnergyError
    : computeEnergyRelativeError(metrics.transmittedPower, metrics.totalFloorPower);
  const focalDepth =
    metrics.lensFocalDepth > 0
      ? metrics.lensFocalDepth
      : (nWater * lensRadius) / (nWater - 1);
  const nRgb =
    Number.isFinite(metrics.nRed) && Number.isFinite(metrics.nBlue)
      ? `${metrics.nRed.toFixed(3)} / ${metrics.nGreen.toFixed(3)} / ${metrics.nBlue.toFixed(3)}`
      : `${nWater.toFixed(3)}`;
  const focalSep =
    Number.isFinite(metrics.focalSeparation)
      ? `${(metrics.focalSeparation * 100).toFixed(1)} cm`
      : "–";
  return {
    nRgb,
    transmittance: `${(metrics.transmittance * 100).toFixed(2)}%`,
    meanRatio: `${metrics.meanRatio.toFixed(3)}×`,
    peakRatio: `${metrics.peakRatio.toFixed(2)}×`,
    energyError: formatEnergyError(relErr),
    focusDepth: `${focalDepth.toFixed(2)} m`,
    focalSeparation: focalSep,
  };
}
