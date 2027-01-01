import { bouncePlateaus, findTrigger, reflectionCoeff, toPixels } from './scope.js';
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

describe("findTrigger", () => {
  // Verified test behavior
  it("finds trigger when crossing level from below", () => {
    assert.equal(findTrigger([0, 0.5, 1.5, 2], 1.0), 2);
  });

  // Verified test behavior
  it("returns -1 for empty samples", () => {
    assert.equal(findTrigger([], 1.0), -1);
  });

  // Verified test behavior
  it("returns -1 if no crossing", () => {
    assert.equal(findTrigger([0, 0.5, 0.9], 1.0), -1);
  });

  // Verified test behavior
  it("finds trigger when first value is below and next is exactly level", () => {
    assert.equal(findTrigger([0.5, 1.0, 1.5], 1.0), 1);
  });
});

describe("toPixels", () => {
  // Verified test behavior
  it("returns empty array for empty samples", () => {
    assert.deepEqual(toPixels([], {}, 100, 100), []);
  });

  // Verified test behavior
  it("converts samples to x, y coordinate pairs", () => {
    const samples = [0, 1];
    const settings = { timeDiv: 0.1, voltsDiv: 1, triggerIndex: 0, sampleTime: 0.01 };
    const pts = toPixels(samples, settings, 100, 100);
    assert.deepEqual(pts, [0, 50, 1, 37.5]);
  });
  
  // Verified test behavior
  it("applies triggerIndex correctly", () => {
    const samples = [0, 1, 2];
    const settings = { timeDiv: 0.1, voltsDiv: 1, triggerIndex: 1, sampleTime: 0.01 };
    const pts = toPixels(samples, settings, 100, 100);
    assert.deepEqual(pts, [0, 37.5, 1, 25]);
  });

  // Verified test behavior
  it("stops processing if x is greater than w", () => {
    const samples = [0, 1, 2];
    const settings = { timeDiv: 0.1, voltsDiv: 1, triggerIndex: 0, sampleTime: 1 };
    const pts = toPixels(samples, settings, 100, 100);
    assert.deepEqual(pts, [0, 50, 100, 37.5]);
  });

  // Shifts sample voltages by yOffset so positive single-ended waveforms can center cleanly on screen.
  it("applies yOffset to center unipolar waveforms", () => {
    const samples = [0.5, 1.0];
    const settings = { timeDiv: 0.1, voltsDiv: 0.25, triggerIndex: 0, sampleTime: 0.01, yOffset: 0.5 };
    const pts = toPixels(samples, settings, 100, 100);
    assert.deepEqual(pts, [0, 50, 1, 25]);
  });
});

describe("reflectionCoeff", () => {
  // Returns zero for a matched load so no reflection wave is generated.
  it("returns zero when termination matches Z0", () => {
    assert.equal(reflectionCoeff(50, 50), 0);
  });

  // Returns plus one for an open circuit and minus one for a short circuit.
  it("returns plus one for open and minus one for short", () => {
    assert.equal(reflectionCoeff(Infinity, 50), 1);
    assert.equal(reflectionCoeff(0, 50), -1);
  });

  // Computes exact signed reflection coefficients for 25 ohm source and 150 ohm load on a 50 ohm line.
  it("computes exact mismatched reflection coefficients", () => {
    assert.ok(Math.abs(reflectionCoeff(25, 50) + 1 / 3) < 1e-12);
    assert.ok(Math.abs(reflectionCoeff(150, 50) - 0.5) < 1e-12);
  });
});

describe("bouncePlateaus", () => {
  // Matched 50 ohm source and load launch a single 0.5 V step with no echoes.
  it("matched line produces one constant plateau", () => {
    const bp = bouncePlateaus(1, 50, 50, 50, 3);
    assert.equal(bp.gammaS, 0);
    assert.equal(bp.gammaL, 0);
    assert.equal(bp.steadyState, 0.5);
    assert.deepEqual(bp.source, [0.5, 0.5, 0.5]);
    assert.deepEqual(bp.load, [0.5, 0.5, 0.5]);
  });

  // Open load doubles the 0.5 V incident step to 1.0 V while short holds the load at 0 V.
  it("open load doubles incident step and short load stays zero", () => {
    const openBp = bouncePlateaus(1, 50, Infinity, 50, 2);
    assert.equal(openBp.steadyState, 1);
    assert.deepEqual(openBp.source, [0.5, 1]);
    assert.deepEqual(openBp.load, [1, 1]);

    const shortBp = bouncePlateaus(1, 50, 0, 50, 2);
    assert.equal(shortBp.steadyState, 0);
    assert.deepEqual(shortBp.source, [0.5, 0]);
    assert.deepEqual(shortBp.load, [0, 0]);
  });

  // Mismatched 25 ohm source and 150 ohm load reproduce exact staircase plateaus and rays.
  it("mismatched 25 ohm and 150 ohm line matches exact staircase", () => {
    const bp = bouncePlateaus(1, 25, 150, 50, 3);
    assert.ok(Math.abs(bp.source[0] - 2 / 3) < 1e-12);
    assert.ok(Math.abs(bp.source[1] - 8 / 9) < 1e-12);
    assert.ok(Math.abs(bp.source[2] - 23 / 27) < 1e-12);
    assert.ok(Math.abs(bp.load[0] - 1.0) < 1e-12);
    assert.ok(Math.abs(bp.load[1] - 5 / 6) < 1e-12);
    assert.ok(Math.abs(bp.load[2] - 31 / 36) < 1e-12);
    assert.ok(Math.abs(bp.steadyState - 150 / 175) < 1e-12);
    assert.equal(bp.rays.length, 6);
    assert.equal(bp.rays[0].from, "source");
    assert.equal(bp.rays[0].to, "load");
  });
});
