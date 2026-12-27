import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bearing, lux, moonText, moonWindowHint, readoutText, swatch, writeReadouts } from "./readouts.js";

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

  // Night light is far under a lux, so below 10 lx it keeps two
  // significant figures: a full moon's 0.23 lx, the moonless 0.0010 lx.
  it("keeps two significant figures for night light", () => {
    assert.equal(lux(0.2304), "0.23 lx");
    assert.equal(lux(0.001), "0.0010 lx");
    assert.equal(lux(9.94), "9.9 lx");
    assert.equal(lux(10), "10 lx");
  });
});

const MOON = {
  moonAltitude: 58.21, moonAzimuth: 131, moonLit: 0.994, moonPhase: "Full",
  moonLux: 0.265, moonLuxLevel: 0.23, moonrise: 14.87, moonset: NaN, glowLux: 0.001,
};

describe("moonWindowHint", () => {
  // Names one or two cardinal window facings that can see a night-time Moon, using "an" before "east".
  it("names cardinal window facings for a night-time moon", () => {
    assert.equal(
      moonWindowHint(58.2, 131, -30),
      "Moon visible through a south- or east-facing window",
    );
    assert.equal(
      moonWindowHint(30, 180, -15),
      "Moon visible through a south-facing window",
    );
    assert.equal(
      moonWindowHint(20, 90, -10),
      "Moon visible through an east-facing window",
    );
    assert.equal(
      moonWindowHint(15, 315, -10),
      "Moon visible through a north- or west-facing window",
    );
  });

  // Normalizes negative and over-360 azimuths to the matching cardinal window.
  it("normalizes wrapped and negative azimuths", () => {
    assert.equal(
      moonWindowHint(22, -90, -12),
      "Moon visible through a west-facing window",
    );
    assert.equal(
      moonWindowHint(22, 450, -12),
      "Moon visible through an east-facing window",
    );
  });

  // Reports daylight hiding and below-horizon or non-finite altitudes explicitly.
  it("reports daylight hiding and below-horizon states", () => {
    assert.equal(moonWindowHint(35, 180, 12), "Hidden in daylight");
    assert.equal(moonWindowHint(0, 180, -20), "Below the horizon");
    assert.equal(moonWindowHint(-8, 220, -20), "Below the horizon");
    assert.equal(moonWindowHint(NaN, 180, -20), "Below the horizon");
  });
});

describe("moonText", () => {
  // A moon high in the south-east: its height, bearing, phase with the
  // lit share, window view hint, its light, and rise and set as clock times ("—" if none).
  it("formats a moon that is up", () => {
    assert.deepEqual(moonText(MOON), {
      "moon-alt": "58.2°", "moon-az": "131° SE", "moon-phase": "Full, 99% lit",
      "moon-window": "Moon visible through a south- or east-facing window",
      "moon-lux": "0.27 lx", moonrise: "14:52", moonset: "—", glow: "0.0010 lx",
    });
  });

  // A moon below the horizon sheds no light: the line says it is down and below the horizon.
  it("says the moon is down", () => {
    const t = moonText({ ...MOON, moonAltitude: -3 });
    assert.equal(t["moon-lux"], "down");
    assert.equal(t["moon-window"], "Below the horizon");
  });

  // Readouts without a moon (an older bridge) add no moon lines at all.
  it("adds nothing without a moon", () => {
    assert.deepEqual(moonText(DAY), {});
    const combined = readoutText({ ...DAY, ...MOON });
    assert.equal(combined["moon-phase"], "Full, 99% lit");
    assert.equal(combined["moon-window"], "Hidden in daylight");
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
