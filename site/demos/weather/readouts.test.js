import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  altitudeText, celsius, cloudReadoutText, cloudText, dewText, gustDelayText, percent, rainText,
  readoutText, writeReadouts,
} from "./readouts.js";

describe("celsius", () => {
  // Temperatures show one decimal place, negative ones with their sign.
  it("formats temperatures to a tenth of a degree", () => {
    assert.equal(celsius(12.345), "12.3 °C");
    assert.equal(celsius(-4), "-4.0 °C");
  });
});

describe("percent", () => {
  // A fraction becomes a whole percentage: 0.93 of clear-sky daylight is 93%.
  it("rounds a fraction to a whole percentage", () => {
    assert.equal(percent(0.928), "93%");
    assert.equal(percent(0), "0%");
    assert.equal(percent(1), "100%");
  });
});

describe("rainText", () => {
  // No rain, or a trace below 0.05 mm/h, reads as dry.
  it("calls a trace of rain dry", () => {
    assert.equal(rainText(0), "dry");
    assert.equal(rainText(0.04), "dry");
    assert.equal(rainText(Number.NaN), "dry");
  });

  // The words follow the usual bands: drizzle under 1 mm/h, rain to 4,
  // heavy rain to 10, then a downpour.
  it("names each band of rain", () => {
    assert.equal(rainText(0.6), "drizzle 0.6 mm/h");
    assert.equal(rainText(2.5), "rain 2.5 mm/h");
    assert.equal(rainText(8), "heavy rain 8.0 mm/h");
    assert.equal(rainText(12), "downpour 12.0 mm/h");
  });
});

describe("cloudText", () => {
  // Forecasters count cloud in eighths of the sky (oktas): 3/8 is
  // scattered, 6/8 broken, 8/8 overcast.
  it("counts cloud in oktas with a word", () => {
    assert.equal(cloudText(0), "0/8 clear");
    assert.equal(cloudText(0.25), "2/8 few");
    assert.equal(cloudText(0.375), "3/8 scattered");
    assert.equal(cloudText(0.75), "6/8 broken");
    assert.equal(cloudText(1), "8/8 overcast");
  });

  // A cover outside 0..1 is clamped rather than giving 10/8.
  it("clamps cover outside the sky", () => {
    assert.equal(cloudText(1.4), "8/8 overcast");
    assert.equal(cloudText(-0.2), "0/8 clear");
  });
});

describe("dewText", () => {
  // Zero, negative, NaN, or trace dew under 0.005 mm reads as none.
  it("calls trace or missing dew none", () => {
    assert.equal(dewText(0), "none");
    assert.equal(dewText(0.004), "none");
    assert.equal(dewText(-0.1), "none");
    assert.equal(dewText(Number.NaN), "none");
  });

  // Visible dawn dew shows two decimal places in millimetres.
  it("formats visible dew depth in millimetres", () => {
    assert.equal(dewText(0.03), "0.03 mm");
    assert.equal(dewText(0.124), "0.12 mm");
  });
});

describe("gustDelayText", () => {
  // Calm or lee-side wind with zero travel time renders as an em dash.
  it("shows a dash when gust travel is zero or non-finite", () => {
    assert.equal(gustDelayText(0), "—");
    assert.equal(gustDelayText(0.04), "—");
    assert.equal(gustDelayText(Number.NaN), "—");
  });

  // Windward gusts show travel time in seconds to one decimal place.
  it("formats gust travel time in seconds", () => {
    assert.equal(gustDelayText(1.2), "1.2 s");
    assert.equal(gustDelayText(0.514), "0.5 s");
  });
});

/** A rainy evening's readouts, as `Weather.readouts()` returns them. */
const RAINY = {
  cloud: 1, rain: 3.2, wind: 6.4, windFrom: 240, gust: 8.1, temperature: 11.26, dewPoint: 9.9,
  humidity: 0.91, feelsLike: 9.04, room: 18.02, heating: 412.6, solar: 0.4, daylight: 0.25,
  outdoorLux: 950, elevation: 4, dropSize: 1.12, dropSpeed: 4.43,
  dewMm: 0.04, sillWetness: 0.87, gustDelay: 1.2,
};

describe("readoutText", () => {
  // Every line of the panel is filled for a rainy evening, with the drops
  // described because it is raining.
  it("fills every line for a rainy evening", () => {
    assert.deepEqual(readoutText(RAINY), {
      cloud: "8/8 overcast",
      daylight: "25% of clear",
      outdoor: "950 lx",
      rain: "rain 3.2 mm/h",
      drops: "1.1 mm at 4.4 m/s",
      wind: "6.4 m/s from 240° SW",
      gust: "8.1 m/s",
      "gust-delay": "1.2 s",
      temperature: "11.3 °C",
      feels: "9.0 °C",
      dew: "9.9 °C",
      humidity: "91%",
      "surface-dew": "0.04 mm",
      "sill-wetness": "87%",
      room: "18.0 °C",
      heating: "413 W",
      solar: "0 W",
    });
  });

  // With the sun down the outdoor light reads "night"; with no rain there
  // are no drops; and a heater under 1 W reads as off.
  it("shows night, no drops and the heating off", () => {
    const t = readoutText({ ...RAINY, rain: 0, elevation: -3, heating: 0.2, dewMm: 0, sillWetness: 0, gustDelay: 0 });
    assert.equal(t.outdoor, "night");
    assert.equal(t.drops, "—");
    assert.equal(t.heating, "off");
    assert.equal(t["surface-dew"], "none");
    assert.equal(t["sill-wetness"], "0%");
    assert.equal(t["gust-delay"], "—");
  });
});

describe("cloudReadoutText", () => {
  // Active cloud layers show the rounded LCL base height and Schneider-Vos cloud family.
  it("formats cloud base height and cloud type for active clouds", () => {
    assert.deepEqual(cloudReadoutText({ baseM: 1250, topM: 2850, cover: 0.55, kind: "Cumulus", lclM: 1249.6 }), {
      "cloud-base": "1250 m",
      "cloud-type": "Cumulus",
    });
  });

  // Clear skies mark the LCL base as clear and fall back cleanly when info is absent.
  it("formats clear skies and missing cloud info", () => {
    assert.deepEqual(cloudReadoutText({ baseM: 1500, topM: 3100, cover: 0, kind: "Cumulus", lclM: 1500 }), {
      "cloud-base": "1500 m (clear)",
      "cloud-type": "clear sky",
    });
    assert.deepEqual(cloudReadoutText(null), {
      "cloud-base": "—",
      "cloud-type": "clear sky",
    });
  });
});

describe("altitudeText", () => {
  // Rounds finite altitudes to whole metres and renders non-finite values as an em dash.
  it("formats altitudes in whole metres", () => {
    assert.equal(altitudeText(5), "5 m");
    assert.equal(altitudeText(1249.7), "1250 m");
    assert.equal(altitudeText(Number.NaN), "—");
  });
});

describe("writeReadouts", () => {
  // Each line lands in the element with id `r-<key>`.
  it("writes each weather line into its element", () => {
    const els = { "r-cloud": {}, "r-rain": {} };
    const doc = { getElementById: (id) => els[id] };
    writeReadouts(doc, { cloud: "3/8 scattered", rain: "dry" });
    assert.equal(els["r-cloud"].textContent, "3/8 scattered");
    assert.equal(els["r-rain"].textContent, "dry");
  });
});
