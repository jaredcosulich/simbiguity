import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bearing, lux, readoutText, swatch, writeReadouts } from "./readouts.js";

describe("bearing", () => {
  // Bearings read as degrees plus the nearest of eight compass points:
  // 90° is east, 247° is nearer south-west than west, 359° is north.
  it("names the nearest compass point", () => {
    assert.equal(bearing(90), "90° E");
    assert.equal(bearing(247), "247° SW");
    assert.equal(bearing(359), "359° N");
    assert.equal(bearing(-90), "-90° W");
  });
});

describe("lux", () => {
  // Bright light reads in thousands of lux (klx), one decimal below
  // 10 klx; dim light in whole lux; none at all as 0 lx.
  it("scales to klx and rounds", () => {
    assert.equal(lux(95000), "95 klx");
    assert.equal(lux(4250), "4.3 klx");
    assert.equal(lux(412.6), "413 lx");
    assert.equal(lux(0), "0 lx");
    assert.equal(lux(NaN), "0 lx");
  });
});

const DAY = {
  elevation: 61.94, azimuth: 180, sunLux: 95000, skyLux: 18000,
  sunrise: 3.8, noon: 12.0, sunset: 20.2, dayLength: 16.4,
  declination: 23.44, airMass: 1.13, color: [1, 0.95, 0.9],
};

describe("readoutText", () => {
  // A normal day: every number formatted with its unit and times as clock
  // times.
  it("formats a normal day", () => {
    assert.deepEqual(readoutText(DAY), {
      elevation: "61.9°", azimuth: "180° S", sun: "95 klx", sky: "18 klx",
      sunrise: "03:48", noon: "12:00", sunset: "20:12", day: "16.40 h",
      declination: "+23.44°", airmass: "1.13",
    });
  });

  // With the sun down there is no beam and no air mass to quote.
  it("says the sun has set", () => {
    const t = readoutText({ ...DAY, elevation: -4, sunLux: 0 });
    assert.equal(t.sun, "set");
    assert.equal(t.airmass, "—");
    assert.equal(t.declination, "+23.44°");
    assert.equal(readoutText({ ...DAY, declination: -23.44 }).declination, "-23.44°");
  });

  // Inside a polar circle there is no sunrise or sunset: a 24-hour day
  // reads "never sets", a 0-hour one "never rises".
  it("names the midnight sun and the polar night", () => {
    const polar = { ...DAY, sunrise: NaN, sunset: NaN };
    assert.equal(readoutText({ ...polar, dayLength: 24 }).sunrise, "never sets");
    assert.equal(readoutText({ ...polar, dayLength: 0 }).sunrise, "never rises");
    assert.equal(readoutText({ ...polar, dayLength: 0 }).sunset, "—");
  });
});

describe("swatch", () => {
  // Linear light is sRGB-encoded for CSS: 1 is 255, 0 is 0, and linear
  // 0.216, only a fifth of the light, already looks half as bright (128):
  // the eye is far more sensitive to changes in dim light. Out-of-range
  // values are clipped.
  it("encodes linear colour as CSS sRGB", () => {
    assert.equal(swatch([1, 0, 0.2159]), "rgb(255, 0, 128)");
    assert.equal(swatch([2, -1, 0.001]), "rgb(255, 0, 3)");
  });
});

describe("writeReadouts", () => {
  // Each readout lands in the element named r-<key>.
  it("writes each line to its element", () => {
    const els = {};
    const doc = { getElementById: (id) => (els[id] ??= { textContent: "" }) };
    writeReadouts(doc, { elevation: "10.0°", day: "8.00 h" });
    assert.equal(els["r-elevation"].textContent, "10.0°");
    assert.equal(els["r-day"].textContent, "8.00 h");
  });
});
