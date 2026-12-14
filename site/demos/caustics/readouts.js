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

export function formatControlLabels(state) {
  return {
    depth: `${state.depth.toFixed(2)} m`,
    sun: `${Math.round(state.sunAltDeg)}°`,
    radius: `${state.lensRadius.toFixed(2)} m`,
    summary: PRESET_SUMMARIES[state.preset] ?? "",
    playLabel: state.playing ? "Pause" : "Play",
    playDisabled: state.preset === "still" || state.preset === "lens",
    showRadius: state.preset === "lens",
  };
}

export function formatReadouts(metrics, lensRadius, nWater = N_WATER) {
  const relErr = computeEnergyRelativeError(metrics.transmittedPower, metrics.totalFloorPower);
  const focalDepth =
    metrics.lensFocalDepth > 0
      ? metrics.lensFocalDepth
      : (nWater * lensRadius) / (nWater - 1);
  return {
    transmittance: `${(metrics.transmittance * 100).toFixed(2)}%`,
    meanRatio: `${metrics.meanRatio.toFixed(3)}×`,
    peakRatio: `${metrics.peakRatio.toFixed(2)}×`,
    energyError: formatEnergyError(relErr),
    focusDepth: `${focalDepth.toFixed(2)} m`,
  };
}
