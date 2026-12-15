const COMPASS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

/** Returns a short compass label (`N`, `NE`, …, `NW`) for meteorological degrees. */
export function compassLabel(deg) {
  const idx = Math.round((((deg % 360) + 360) % 360) / 45) % 8;
  return COMPASS[idx];
}

/** Formats duration in seconds cleanly as `mm:ss` or `Xs`. */
export function formatTime(seconds) {
  const s = Math.max(0, Math.round(seconds));
  const mins = Math.floor(s / 60);
  const rem = s % 60;
  return mins > 0 ? `${mins}m ${String(rem).padStart(2, "0")}s` : `${s} s`;
}

/** Converts decoded WASM summary readouts into human-readable display strings. */
export function readoutTextFor(r, stepMs) {
  const chPerHr = r.peakSpreadRateMs / 0.005588;
  return {
    time: formatTime(r.timeS),
    rate: `${r.peakSpreadRateMs.toFixed(2)} m/s (${chPerHr.toFixed(0)} ch/h)`,
    intensity:
      r.peakIntensityKwM >= 1000
        ? `${(r.peakIntensityKwM / 1000).toFixed(2)} MW/m`
        : `${r.peakIntensityKwM.toFixed(0)} kW/m`,
    flame: `${r.peakFlameLengthM.toFixed(2)} m`,
    area: `${r.affectedAreaHa.toFixed(2)} ha`,
    front: `${r.burningCells} burning / ${r.burnedCells} burned`,
    lb: `${r.aspectRatio.toFixed(2)} : 1`,
    wind: `${r.windSpeedMs.toFixed(1)} / ${r.midflameWindMs.toFixed(1)} m/s`,
    moisture: `${r.deadMoisturePct.toFixed(0)}%`,
    spots: String(r.spotIgnitions),
    stepMs: stepMs === null ? "–" : `${stepMs.toFixed(2)} ms`,
  };
}
