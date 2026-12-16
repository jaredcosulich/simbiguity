import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { compassLabel, formatTime, readoutTextFor } from "./format.js";

describe("wildfire format helpers", () => {
  // compassLabel maps meteorological degrees including wrap-around and negatives to 8-point labels
  it("maps meteorological degrees to 8-point compass labels", () => {
    assert.equal(compassLabel(0), "N");
    assert.equal(compassLabel(45), "NE");
    assert.equal(compassLabel(90), "E");
    assert.equal(compassLabel(180), "S");
    assert.equal(compassLabel(270), "W");
    assert.equal(compassLabel(360), "N");
    assert.equal(compassLabel(-90), "W");
  });

  // formatTime renders seconds below a minute and padded minutes-and-seconds above a minute
  it("formats elapsed seconds cleanly across minute boundaries", () => {
    assert.equal(formatTime(-3), "0 s");
    assert.equal(formatTime(42.4), "42 s");
    assert.equal(formatTime(65), "1m 05s");
    assert.equal(formatTime(600), "10m 00s");
  });

  // readoutTextFor formats all summary metrics including kW/m vs MW/m scaling and null step time
  it("formats readout metrics with kW/m and MW/m intensity units", () => {
    const low = readoutTextFor(
      {
        timeS: 90,
        peakSpreadRateMs: 0.5588,
        peakIntensityKwM: 450,
        peakFlameLengthM: 1.29,
        affectedAreaHa: 1.35,
        burningCells: 18,
        burnedCells: 42,
        aspectRatio: 1.04,
        windSpeedMs: 2.5,
        midflameWindMs: 1.1,
        deadMoisturePct: 6,
        spotIgnitions: 0,
      },
      null,
    );
    assert.equal(low.time, "1m 30s");
    assert.equal(low.rate, "0.56 m/s (100 ch/h)");
    assert.equal(low.intensity, "450 kW/m");
    assert.equal(low.flame, "1.29 m");
    assert.equal(low.area, "1.35 ha");
    assert.equal(low.front, "18 burning / 42 burned");
    assert.equal(low.lb, "1.04 : 1");
    assert.equal(low.wind, "2.5 / 1.1 m/s");
    assert.equal(low.moisture, "6%");
    assert.equal(low.spots, "0");
    assert.equal(low.stepMs, "–");

    const high = readoutTextFor(
      {
        timeS: 12,
        peakSpreadRateMs: 1.2,
        peakIntensityKwM: 2500,
        peakFlameLengthM: 2.84,
        affectedAreaHa: 3.1,
        burningCells: 30,
        burnedCells: 100,
        aspectRatio: 2.55,
        windSpeedMs: 12,
        midflameWindMs: 5.2,
        deadMoisturePct: 5,
        spotIgnitions: 4,
      },
      0.85,
    );
    assert.equal(high.intensity, "2.50 MW/m");
    assert.equal(high.spots, "4");
    assert.equal(high.stepMs, "0.85 ms");
  });
});
