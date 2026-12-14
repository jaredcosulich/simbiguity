import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  computeEnergyRelativeError,
  formatControlLabels,
  formatEnergyError,
  formatReadouts,
} from "./readouts.js";
import { createInitialState } from "./state.js";

describe("computeEnergyRelativeError", () => {
  // Verifies energy relative error calculation and zero fallback for non-positive power
  test("computes relative difference and guards zero transmitted power", () => {
    assert.ok(Math.abs(computeEnergyRelativeError(10.0, 10.0) - 0) < 1e-15);
    assert.ok(Math.abs(computeEnergyRelativeError(10.0, 10.5) - 0.05) < 1e-12);
    assert.equal(computeEnergyRelativeError(0, 1.0), 0);
    assert.equal(computeEnergyRelativeError(Number.NaN, 1.0), 0);
  });
});

describe("formatEnergyError", () => {
  // Verifies tiny energy errors format as machine precision and larger errors use scientific notation
  test("formats sub-1e-12 errors as machine zero and larger values exponentially", () => {
    assert.equal(formatEnergyError(0), "< 1e-12");
    assert.equal(formatEnergyError(5e-14), "< 1e-12");
    assert.equal(formatEnergyError(Number.NaN), "< 1e-12");
    assert.equal(formatEnergyError(2.5e-6), "2.5e-6");
  });
});

describe("formatControlLabels", () => {
  // Verifies slider labels and playback flags reflect ripples and lens presets
  test("formats control values and button flags for ripples and lens presets", () => {
    const ripples = formatControlLabels(createInitialState());
    assert.equal(ripples.depth, "1.00 m");
    assert.equal(ripples.sun, "75°");
    assert.equal(ripples.radius, "0.25 m");
    assert.equal(ripples.playLabel, "Pause");
    assert.equal(ripples.playDisabled, false);
    assert.equal(ripples.showRadius, false);
    assert.ok(ripples.summary.includes("Gentle ripples"));

    const lens = formatControlLabels({
      ...createInitialState(),
      preset: "lens",
      sunAltDeg: 90,
      playing: false,
    });
    assert.equal(lens.playLabel, "Play");
    assert.equal(lens.playDisabled, true);
    assert.equal(lens.showRadius, true);
  });
});

describe("formatReadouts", () => {
  // Verifies optical readouts format transmittance, irradiance ratios, energy error, and focal depth
  test("formats bridge metrics and falls back to analytic focal depth when non-lens", () => {
    const ripplesRo = formatReadouts(
      {
        transmittance: 0.9796,
        meanRatio: 1.0,
        peakRatio: 2.345,
        transmittedPower: 3.5,
        totalFloorPower: 3.5,
        lensFocalDepth: 0,
      },
      0.25,
      1.333,
    );
    assert.equal(ripplesRo.transmittance, "97.96%");
    assert.equal(ripplesRo.meanRatio, "1.000×");
    assert.equal(ripplesRo.peakRatio, "2.35×");
    assert.equal(ripplesRo.energyError, "< 1e-12");
    assert.equal(ripplesRo.focusDepth, "1.00 m");

    const lensRo = formatReadouts(
      {
        transmittance: 0.9796,
        meanRatio: 1.001,
        peakRatio: 6.4,
        transmittedPower: 3.5,
        totalFloorPower: 3.5 + 3.5e-10,
        lensFocalDepth: 1.2,
      },
      0.25,
      1.333,
    );
    assert.equal(lensRo.focusDepth, "1.20 m");
    assert.equal(lensRo.energyError, "1.0e-10");
  });
});
