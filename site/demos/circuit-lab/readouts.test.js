import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  amplitudeOverPeriod,
  formatReadouts,
  peakOverPeriod,
  phaseLagDegrees,
  readProbeValues,
  resolveExperimentName,
} from "./readouts.js";
import { formatLabReadouts } from "./lab.js";

describe("formatReadouts", () => {
  // Formats circuit-lab readout maps into labelled values with zero occurrences of [object Object].
  it("circuit_lab_readouts_are_formatted", () => {
    const sample = {
      "Current (A)": 0.02,
      "Vf (V)": 1.8004,
      "Peak Out (V)": 9.29,
      "Blown": false,
      "Tiny (A)": 0.000042,
      "Zero (V)": 0,
      "Issue": "",
    };
    const formatted = formatLabReadouts(sample);
    const badOccurrences = (formatted.match(/\[object Object\]/g) || []).length;
    assert.equal(badOccurrences, 0);
    assert.equal(formatted, formatReadouts(sample));
    assert.equal(
      formatted,
      [
        "Current (A): 0.020",
        "Vf (V): 1.800",
        "Peak Out (V): 9.290",
        "Blown: No",
        "Tiny (A): 4.20e-5",
        "Zero (V): 0.000",
      ].join("\n"),
    );
  });

  // Handles null, undefined, plain strings, primitives, booleans, and non-finite numbers cleanly.
  it("handles null strings booleans and non-finite numbers", () => {
    assert.equal(formatReadouts(null), "");
    assert.equal(formatReadouts(undefined), "");
    assert.equal(formatReadouts("already formatted"), "already formatted");
    assert.equal(formatReadouts(42), "42");
    assert.equal(formatReadouts({ Active: true, Overflow: Number.POSITIVE_INFINITY, Missing: null }), "Active: Yes\nOverflow: Infinity");
  });
});

describe("resolveExperimentName", () => {
  // Maps legacy rc_lowpass and rc_square aliases onto current experiment keys.
  it("maps legacy RC experiment aliases to current keys", () => {
    assert.equal(resolveExperimentName("rc_lowpass"), "rc");
    assert.equal(resolveExperimentName("rc_square"), "square_rc");
  });

  // Leaves canonical experiment keys and non-strings unchanged.
  it("preserves canonical keys and non-string values", () => {
    assert.equal(resolveExperimentName("led"), "led");
    assert.equal(resolveExperimentName("rlc"), "rlc");
    assert.equal(resolveExperimentName("ladder"), "ladder");
    assert.equal(resolveExperimentName(null), null);
  });
});

describe("readProbeValues", () => {
  // Returns null when no probe is provided.
  it("returns null for missing probe", () => {
    assert.equal(readProbeValues(null), null);
    assert.equal(readProbeValues(undefined), null);
  });

  // Unpacks odd-indexed values from interleaved time-value probe buffers into a fresh Float64Array.
  it("extracts values into an independent Float64Array", () => {
    const shared = new Float64Array([0.0, 1.5, 0.1, -2.25, 0.2, 3.75]);
    const probe = { read: () => shared };
    const values = readProbeValues(probe);
    shared.fill(99);
    assert.ok(values instanceof Float64Array);
    assert.deepEqual(Array.from(values), [1.5, -2.25, 3.75]);
  });

  // Handles an empty probe buffer cleanly.
  it("returns empty Float64Array for empty buffer", () => {
    const values = readProbeValues({ read: () => new Float64Array(0) });
    assert.equal(values.length, 0);
  });
});

describe("peakOverPeriod", () => {
  // Returns zero for null or empty sample arrays.
  it("returns zero for null or empty samples", () => {
    assert.equal(peakOverPeriod(null, 10), 0);
    assert.equal(peakOverPeriod([], 10), 0);
  });

  // Measures the peak over only the trailing period window, ignoring earlier startup transients.
  it("measures peak over trailing period window only", () => {
    const samples = new Float64Array([50, 40, 0, 4.5, 9.29, 3.1, 0]);
    assert.equal(peakOverPeriod(samples, 5), 9.29);
  });

  // Handles shorter buffers than one full period and negative values cleanly.
  it("handles buffers shorter than one period", () => {
    assert.equal(peakOverPeriod(new Float64Array([-3, -1.5, -2]), 20), -1.5);
  });
});

describe("amplitudeOverPeriod", () => {
  // Returns zero for null or empty sample arrays.
  it("returns zero for null or empty samples", () => {
    assert.equal(amplitudeOverPeriod(null, 10), 0);
    assert.equal(amplitudeOverPeriod([], 10), 0);
  });

  // Computes half peak-to-peak amplitude over the trailing period even with a DC offset.
  it("computes half peak-to-peak over trailing period", () => {
    const n = 200;
    const samples = new Float64Array(n * 2);
    for (let i = 0; i < samples.length; i++) {
      const amp = i < n ? 5.0 : 0.707;
      samples[i] = 2.0 + amp * Math.sin((2 * Math.PI * i) / n);
    }
    assert.ok(Math.abs(amplitudeOverPeriod(samples, n) - 0.707) < 1e-3);
  });

  // Returns zero for a constant DC trace.
  it("returns zero for flat trace", () => {
    assert.equal(amplitudeOverPeriod(new Float64Array([3.3, 3.3, 3.3, 3.3]), 4), 0);
  });
});

describe("phaseLagDegrees", () => {
  // Measures 45 degree phase lag between two sine waves using linear zero-crossing interpolation.
  it("measures 45 degree phase lag accurately", () => {
    const freq = 159.15;
    const samplesPerPeriod = 200;
    const sampleTime = 1 / freq / samplesPerPeriod;
    const total = samplesPerPeriod * 3;
    const ch1 = new Float64Array(total);
    const ch2 = new Float64Array(total);
    const lagRad = Math.PI / 4;
    for (let i = 0; i < total; i++) {
      const phase = 2 * Math.PI * freq * i * sampleTime;
      ch1[i] = Math.sin(phase);
      ch2[i] = 0.707 * Math.sin(phase - lagRad);
    }
    const lag = phaseLagDegrees(ch1, ch2, freq, sampleTime, samplesPerPeriod);
    assert.ok(Math.abs(lag - 45) < 0.1, `expected ~45 deg, got ${lag}`);
  });

  // Measures 90 degree quadrature lag and near-zero lag for in-phase signals.
  it("measures zero and ninety degree phase lags", () => {
    const freq = 100;
    const samplesPerPeriod = 200;
    const sampleTime = 1 / freq / samplesPerPeriod;
    const total = samplesPerPeriod * 3;
    const ch1 = new Float64Array(total);
    const ch90 = new Float64Array(total);
    for (let i = 0; i < total; i++) {
      const phase = 2 * Math.PI * freq * i * sampleTime;
      ch1[i] = Math.sin(phase);
      ch90[i] = Math.sin(phase - Math.PI / 2);
    }
    assert.ok(Math.abs(phaseLagDegrees(ch1, ch1, freq, sampleTime, samplesPerPeriod)) < 0.01);
    assert.ok(Math.abs(phaseLagDegrees(ch1, ch90, freq, sampleTime, samplesPerPeriod) - 90) < 0.1);
  });

  // Returns zero safely for null, too-short, or non-crossing signals.
  it("returns zero for null short or non-crossing signals", () => {
    assert.equal(phaseLagDegrees(null, new Float64Array(10), 100, 1e-4, 100), 0);
    assert.equal(phaseLagDegrees(new Float64Array([1]), new Float64Array([1]), 100, 1e-4, 100), 0);
    assert.equal(
      phaseLagDegrees(new Float64Array([1, 1, 1, 1]), new Float64Array([1, 1, 1, 1]), 100, 1e-4, 4),
      0,
    );
  });
});
