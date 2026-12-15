import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { copyForScene } from "./copy.js";
import {
  fmtCoords,
  fmtMoment,
  fmtNum,
  fmtPgv,
  fmtSec,
  fmtYears,
  formatSliderValues,
  readoutTextFor,
} from "./format.js";

describe("copyForScene", () => {
  // Returns complete title, blurb, caption, and legend swatches for all four scenes
  it("returns copy metadata for all scenes and falls back to block", () => {
    for (const scene of ["block", "ofc", "triangulate", "waves"]) {
      const copy = copyForScene(scene);
      assert.ok(copy.title.length > 0);
      assert.ok(copy.blurb.length > 0);
      assert.ok(copy.caption.length > 0);
      assert.ok(Array.isArray(copy.legend) && copy.legend.length >= 3);
    }
    assert.equal(copyForScene("missing").title, copyForScene("block").title);
  });
});

describe("Quakes scalar formatters", () => {
  // Formats numbers, seconds, PGV, seismic moment, coordinates, and years with safe fallbacks
  it("formats physical units and returns dash on invalid values", () => {
    assert.equal(fmtNum(1.234, 2), "1.23");
    assert.equal(fmtNum(Number.NaN), "–");
    assert.equal(fmtSec(2.5), "2.50 s");
    assert.equal(fmtSec(0), "–");
    assert.equal(fmtPgv(0.15), "15.0 cm/s");
    assert.equal(fmtPgv(0.025), "2.50 cm/s");
    assert.equal(fmtPgv(0.004), "0.400 cm/s");
    assert.equal(fmtPgv(-1), "–");
    assert.equal(fmtMoment(1e18), "1.00×10^18 N·m");
    assert.equal(fmtMoment(0), "–");
    assert.equal(fmtCoords(18.0, -12.0), "(18.0, -12.0) km");
    assert.equal(fmtCoords(Number.NaN, 0), "–");
    assert.equal(fmtYears(420), "420 yr");
    assert.equal(fmtYears(2500), "2.50 kyr");
  });
});

describe("formatSliderValues", () => {
  // Formats slider value readouts and adapts the step button caption per scene
  it("formats slider captions and scene-dependent step labels", () => {
    const blk = formatSliderValues({
      scene: "block",
      speed: 0.28,
      alpha: 0.22,
      magnitude: 6.2,
      play: true,
    });
    assert.equal(blk.speedLabel, "0.28 m/s");
    assert.equal(blk.stepLabel, "+60 steps");
    assert.equal(blk.playLabel, "Pause");

    const ofc = formatSliderValues({
      scene: "ofc",
      speed: 0.28,
      alpha: 0.2,
      magnitude: 6.2,
      play: false,
    });
    assert.equal(ofc.alphaLabel, "0.20");
    assert.equal(ofc.stepLabel, "+1,000 quakes");
    assert.equal(ofc.playLabel, "Play");

    const waves = formatSliderValues({
      scene: "waves",
      speed: 0.28,
      alpha: 0.2,
      magnitude: 7.1,
      play: true,
    });
    assert.equal(waves.magLabel, "Mw 7.1");
    assert.equal(waves.stepLabel, "+5 s");
  });
});

describe("readoutTextFor", () => {
  // Formats single-block, chain, OFC, triangulate, and waves readouts from snapshots
  it("formats readout maps across all four scenes", () => {
    const empty = readoutTextFor(null);
    assert.deepEqual(empty, { values: {}, labels: {} });

    const single = readoutTextFor({
      readouts: {
        sceneCode: 0,
        steps: 160,
        blockCount: 1,
        slipping: false,
        springForce: 1.5,
        staticFriction: 2.4,
        slipCount: 2,
        theoryStickPeriod: 2.5,
        measuredStickPeriod: 2.5,
        periodRatio: 1.0,
      },
    });
    assert.equal(single.values.steps, "160");
    assert.equal(single.values["block-ratio"], "1.000000×");
    assert.equal(single.labels["block-theory"], "Theory 2(Fs−Fd)/(k·v)");

    const chain = readoutTextFor({
      readouts: {
        sceneCode: 0,
        steps: 80,
        blockCount: 12,
        slippingBlocks: 3,
        maxForce: 2.1,
        staticFriction: 2.2,
        eventCount: 4,
        lastMagnitude: 4.5,
        lastRuptureBlocks: 5,
        lastTotalSlip: 1.4,
      },
    });
    assert.equal(chain.values["block-phase"], "3 / 12 slipping");
    assert.equal(chain.labels["block-measured"], "Blocks ruptured");

    const ofc = readoutTextFor({
      readouts: {
        sceneCode: 1,
        steps: 100,
        years: 3200,
        catalogSize: 4500,
        akiB: 1.01,
        akiBError: 0.02,
        fitR2: 0.992,
        maxMagnitude: 6.1,
      },
    });
    assert.equal(ofc.values["ofc-years"], "3.20 kyr");
    assert.equal(ofc.values["ofc-b"], "1.01 ± 0.02");

    const triStations = new Float64Array(30);
    triStations[2] = 100;
    triStations[5] = 11.9;
    triStations[12] = 80;
    triStations[15] = 9.52;
    triStations[22] = 75;
    triStations[25] = 8.93;
    const tri = readoutTextFor({
      readouts: { sceneCode: 2, steps: 90, trueX: 18, trueY: -12, estX: 18, estY: -12, rmsKm: 0.0 },
      stations: triStations,
    });
    assert.equal(tri.values["tri-rms"], "0.000 km");
    assert.ok(tri.values["tri-spa"].includes("11.90 s"));

    const waveStations = new Float64Array(40);
    waveStations[5] = 1.2;
    waveStations[6] = 0.25;
    waveStations[15] = 4.8;
    waveStations[16] = 0.06;
    waveStations[25] = 11.9;
    waveStations[26] = 0.015;
    waveStations[35] = 23.8;
    waveStations[36] = 0.004;
    const waves = readoutTextFor({
      readouts: { sceneCode: 3, steps: 110, magnitude: 6.2, momentNm: 2.5e18 },
      stations: waveStations,
    });
    assert.equal(waves.values["wave-mag"], "Mw 6.2");
    assert.ok(waves.values["wave-10"].includes("25.0 cm/s"));
  });
});
