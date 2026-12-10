import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { READOUT, readoutText } from "./readouts.js";

describe("READOUT", () => {
  // ABI readout slot indices are contiguous from 0 through 11.
  it("maps contiguous ABI slots from zero through eleven", () => {
    assert.deepEqual(Object.values(READOUT), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
  });
});

describe("readoutText", () => {
  // Hourglass preset formats flow rate, Beverloo prediction and passed grain count with units.
  it("formats hourglass flow readouts with engineering units", () => {
    const text = readoutText({
      time: 2.5,
      preset: 0,
      material: 0,
      grains: 1200,
      measuredRepose: 33.8,
      catalogRepose: 34.0,
      moisture: 0.0,
      flowRate: 18.2,
      beverlooRate: 18.2,
      grainsPassed: 420,
      footprintVol: 0,
      volumeError: 0,
    });
    assert.deepEqual(text, {
      time: "2.50 s",
      material: "Dry sand",
      grains: "1200",
      measuredRepose: "33.8°",
      catalogRepose: "34.0°",
      moisture: "0%",
      flowRate: "18.2 g/s",
      beverlooRate: "18.2 g/s",
      grainsPassed: "420",
      footprintVol: "–",
      volumeError: "–",
    });
  });

  // Beach walk preset shows the height-field resolution, displaced volume and scientific-notation conservation error.
  it("formats beach walk height field and volume conservation readouts", () => {
    const text = readoutText({
      time: 4.1,
      preset: 3,
      material: 1,
      grains: 0,
      measuredRepose: 0,
      catalogRepose: 45.0,
      moisture: 0.25,
      flowRate: 0,
      beverlooRate: 0,
      grainsPassed: 0,
      footprintVol: 0.84,
      volumeError: 1.2e-15,
    });
    assert.equal(text.material, "Wet sand");
    assert.equal(text.grains, "height field (64×64)");
    assert.equal(text.measuredRepose, "–");
    assert.equal(text.moisture, "25%");
    assert.equal(text.flowRate, "–");
    assert.equal(text.footprintVol, "0.84 L");
    assert.equal(text.volumeError, "1.2e-15");
  });

  // Out-of-range material index falls back to Dry sand without throwing.
  it("falls back to Dry sand on out of range material id", () => {
    const text = readoutText({
      time: 0,
      preset: 1,
      material: 99,
      grains: 500,
      measuredRepose: 35.0,
      catalogRepose: 34.0,
      moisture: 0.1,
      flowRate: 0,
      beverlooRate: 0,
      grainsPassed: 0,
      footprintVol: 0,
      volumeError: 0,
    });
    assert.equal(text.material, "Dry sand");
    assert.equal(text.grainsPassed, "–");
  });
});
