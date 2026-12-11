import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  decodeAxonPropagate,
  decodeFiCurve,
  decodeHelmholtz,
  decodeHh,
  decodeOscillator,
} from "./neurons-decode.js";

describe("decodeHh", () => {
  // Unpacks interleaved 6-tuples and converts negative spike sentinels to null.
  it("decodes traces and null spike sentinels", () => {
    const res = decodeHh(
      [0, -65, 0.05, 0.6, 0.32, 0, 1.5, 36.2, 0.92, 0.35, 0.45, 15],
      [-65, 36.2, -76, 1, 2.4, -1, 1.0, 0],
      2,
    );
    assert.deepEqual(res.tMs, [0, 1.5]);
    assert.deepEqual(res.vMv, [-65, 36.2]);
    assert.deepEqual(res.iExt, [0, 15]);
    assert.equal(res.metrics.firstSpikeMs, 2.4);
    assert.equal(res.metrics.secondSpikeMs, null);
    assert.equal(res.metrics.phiTemp, 1.0);
  });

  // Handles zero samples cleanly without throwing.
  it("handles zero samples cleanly", () => {
    const res = decodeHh([], [-65, -65, -65, 0, -1, -1, 1.0, 0], 0);
    assert.equal(res.tMs.length, 0);
    assert.equal(res.metrics.firstSpikeMs, null);
    assert.equal(res.metrics.spikeCount, 0);
  });

  // Preserves both spike timestamps when two spikes occurred.
  it("preserves both spike times when non-negative", () => {
    const res = decodeHh([0, -65, 0, 0, 0, 0], [-65, 34, -75, 2, 2.5, 12.8, 3.0, 0], 1);
    assert.equal(res.metrics.firstSpikeMs, 2.5);
    assert.equal(res.metrics.secondSpikeMs, 12.8);
    assert.equal(res.metrics.phiTemp, 3.0);
  });
});

describe("decodeFiCurve", () => {
  // Unpacks current, simulated rate, and analytic rate triples plus rheobase metrics.
  it("decodes f-I curve triples and summary metrics", () => {
    const res = decodeFiCurve(
      [1.0, 0, 0, 2.0, 72.1, 72.13],
      [1.5, 72.13, 1.0, 145.0, 0, 0, 0, 0],
      2,
    );
    assert.deepEqual(res.currentsNa, [1.0, 2.0]);
    assert.deepEqual(res.simulatedHz, [0, 72.1]);
    assert.deepEqual(res.analyticHz, [0, 72.13]);
    assert.equal(res.metrics.rheobaseNa, 1.5);
    assert.equal(res.metrics.capacitanceNf, 1.0);
  });

  // Returns empty arrays when count is zero.
  it("returns empty arrays for zero points", () => {
    const res = decodeFiCurve([], [1.5, 72.13, 1.0, 0, 0, 0, 0, 0], 0);
    assert.deepEqual(res.currentsNa, []);
    assert.equal(res.metrics.maxRateHz, 0);
  });
});

describe("decodeAxonPropagate", () => {
  // Slices positions, active mask, frame times, voltage matrix, and electrode traces.
  it("decodes spacetime matrix and active node booleans", () => {
    const flat = [
      0.2, 1.2, // positions
      1.0, 0.0, // isActive (node then passive internode)
      0.0, 0.5, // frameTimes
      -65, -65, 32, -62, // 2 frames x 2 compartments
      -65, -65, 32, -62, // elecA, elecB
    ];
    const met = [2, 2, 0, 1, 0.3, -1, 22.9, 2.0];
    const res = decodeAxonPropagate(flat, met);
    assert.deepEqual(res.positionsMm, [0.2, 1.2]);
    assert.deepEqual(res.isActive, [true, false]);
    assert.deepEqual(res.voltageMatrix, [
      [-65, -65],
      [32, -62],
    ]);
    assert.equal(res.metrics.elecAPosMm, 0.2);
    assert.equal(res.metrics.elecBPosMm, 1.2);
    assert.equal(res.metrics.arrivalAMs, 0.3);
    assert.equal(res.metrics.arrivalBMs, null);
    assert.equal(res.metrics.velocityMPerS, 22.9);
  });

  // Falls back to zero electrode positions when indices are out of range.
  it("falls back to zero position when cable is empty", () => {
    const res = decodeAxonPropagate([], [0, 0, 0, 0, -1, -1, 0, 0]);
    assert.equal(res.metrics.elecAPosMm, 0);
    assert.equal(res.metrics.elecBPosMm, 0);
    assert.equal(res.voltageMatrix.length, 0);
  });
});

describe("decodeHelmholtz", () => {
  // Decodes near and far traces along with latency subtraction metrics.
  it("decodes Helmholtz traces and latency metrics", () => {
    const res = decodeHelmholtz(
      [0, -65, -65, 1.5, 35, -60],
      [16.0, 1.2, 2.05, 0.85, 18.8, 24.0, 8.0, 32.0],
      2,
    );
    assert.deepEqual(res.nearTraceMv, [-65, 35]);
    assert.deepEqual(res.farTraceMv, [-65, -60]);
    assert.equal(res.metrics.separationMm, 16.0);
    assert.equal(res.metrics.nearLatencyMs, 1.2);
    assert.equal(res.metrics.farLatencyMs, 2.05);
    assert.equal(res.metrics.velocityMPerS, 18.8);
  });

  // Converts negative latency sentinels to null when no spike arrived.
  it("converts negative arrival latencies to null", () => {
    const res = decodeHelmholtz([], [16.0, -1, -1, 0, 0, 24, 8, 32], 0);
    assert.equal(res.metrics.nearLatencyMs, null);
    assert.equal(res.metrics.farLatencyMs, null);
  });
});

describe("decodeOscillator", () => {
  // Decodes 5-tuple voltage and conductance traces and rounds integer spike counts.
  it("decodes oscillator traces and rounds spike metrics", () => {
    const res = decodeOscillator(
      [0, -65, -65, 0, 0, 8.5, 34, -78, 1.15, 0.05],
      [7.0, 7.0, 13.0, 17.0, 0, 0, 0, 0],
      2,
    );
    assert.deepEqual(res.vAMv, [-65, 34]);
    assert.deepEqual(res.vBMv, [-65, -78]);
    assert.deepEqual(res.gAB, [0, 1.15]);
    assert.deepEqual(res.gBA, [0, 0.05]);
    assert.equal(res.metrics.spikesA, 7);
    assert.equal(res.metrics.spikesB, 7);
    assert.equal(res.metrics.alternations, 13);
    assert.equal(res.metrics.meanPeriodMs, 17.0);
  });

  // Handles zero samples for an empty trace cleanly.
  it("handles zero oscillator samples cleanly", () => {
    const res = decodeOscillator([], [0, 0, 0, 0, 0, 0, 0, 0], 0);
    assert.equal(res.tMs.length, 0);
    assert.equal(res.metrics.alternations, 0);
  });
});
