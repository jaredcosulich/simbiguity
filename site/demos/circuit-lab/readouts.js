// Pure readout measurement, formatting, and experiment alias helpers for Circuit Lab.
import { findTrigger } from "./scope.js";

const EXPERIMENT_ALIASES = Object.freeze({
  rc_lowpass: "rc",
  rc_square: "square_rc",
  "long-cable": "long_cable",
});

/** Extracts the value channel from a probe's interleaved `[t, v, ...]` buffer into a fresh array. */
export function readProbeValues(probe) {
  if (!probe) return null;
  const raw = probe.read();
  const n = raw.length >> 1;
  const values = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    values[i] = raw[i * 2 + 1];
  }
  return values;
}

/** Returns the maximum sample over the trailing `samplesPerPeriod` samples. */
export function peakOverPeriod(samples, samplesPerPeriod) {
  if (!samples || samples.length === 0) return 0;
  const start = Math.max(0, samples.length - samplesPerPeriod);
  let peak = -Infinity;
  for (let i = start; i < samples.length; i++) {
    if (samples[i] > peak) peak = samples[i];
  }
  return peak === -Infinity ? 0 : peak;
}

/** Returns half the peak-to-peak swing over the trailing `samplesPerPeriod` samples. */
export function amplitudeOverPeriod(samples, samplesPerPeriod) {
  if (!samples || samples.length === 0) return 0;
  const start = Math.max(0, samples.length - samplesPerPeriod);
  let min = Infinity;
  let max = -Infinity;
  for (let i = start; i < samples.length; i++) {
    const v = samples[i];
    if (v < min) min = v;
    if (v > max) max = v;
  }
  return min === Infinity ? 0 : (max - min) / 2;
}

function interpolatedCrossing(samples, idx) {
  const v0 = samples[idx - 1];
  const v1 = samples[idx];
  const dv = v1 - v0;
  const frac = dv !== 0 ? -v0 / dv : 0;
  return idx - 1 + frac;
}

/** Measures the phase lag in degrees of `ch2` behind `ch1` from rising zero crossings. */
export function phaseLagDegrees(ch1, ch2, freq, sampleTime, samplesPerPeriod) {
  if (!ch1 || !ch2) return 0;
  const n = Math.min(ch1.length, ch2.length);
  if (n < 2) return 0;
  const win = Math.min(n, samplesPerPeriod * 2);
  const w1 = ch1.subarray(ch1.length - win);
  const w2 = ch2.subarray(ch2.length - win);
  const i1 = findTrigger(w1, 0);
  if (i1 < 1) return 0;
  const rel2 = findTrigger(w2.subarray(i1 - 1), 0);
  if (rel2 < 1) return 0;
  const i2 = i1 - 1 + rel2;
  const dt = (interpolatedCrossing(w2, i2) - interpolatedCrossing(w1, i1)) * sampleTime;
  let deg = dt * 360 * freq;
  if (deg < 0) deg += 360;
  if (deg >= 360) deg -= 360;
  return deg;
}

/** Maps legacy URL hash experiment aliases to current `EXPERIMENTS` keys. */
export function resolveExperimentName(name) {
  if (typeof name !== "string") return name;
  return EXPERIMENT_ALIASES[name] || name;
}

/**
 * Formats a readout map (or string) into human-readable labelled lines.
 * Numbers are rounded cleanly; booleans render as Yes/No; empty strings are omitted.
 */
export function formatReadouts(readouts) {
  if (readouts == null) return "";
  if (typeof readouts === "string") return readouts;
  if (typeof readouts !== "object") return String(readouts);
  const lines = [];
  for (const [label, value] of Object.entries(readouts)) {
    if (value === null || value === undefined || value === "") continue;
    let formatted;
    if (typeof value === "number") {
      if (!Number.isFinite(value)) formatted = String(value);
      else if (value === 0) formatted = "0.000";
      else if (Math.abs(value) < 0.001) formatted = value.toExponential(2);
      else formatted = value.toFixed(3);
    } else if (typeof value === "boolean") {
      formatted = value ? "Yes" : "No";
    } else {
      formatted = String(value);
    }
    lines.push(`${label}: ${formatted}`);
  }
  return lines.join("\n");
}
