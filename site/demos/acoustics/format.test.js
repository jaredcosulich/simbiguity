import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bandLabel, decibels, materialLabel, metres, muffleText, percent, seconds } from "./format.js";

describe("muffleText", () => {
  // At 20 kHz or more nothing audible was filtered away, so the tone is clear.
  it("says clear when nothing was filtered", () => {
    assert.equal(muffleText(20000), "clear");
    assert.equal(muffleText(22050), "clear");
  });

  // Below that, it names the frequency the muffling starts at, rounded.
  it("names where the muffling starts", () => {
    assert.equal(muffleText(707.1), "muffled above 707 Hz");
  });
});

describe("bandLabel", () => {
  // Bands under 1 kHz are written in hertz, the rest in kilohertz.
  it("writes kilohertz from 1000 up", () => {
    assert.equal(bandLabel(125), "125");
    assert.equal(bandLabel(1000), "1 k");
    assert.equal(bandLabel(4000), "4 k");
  });
});

describe("percent", () => {
  // A fraction becomes a whole percentage, rounded to the nearest.
  it("rounds to a whole percentage", () => {
    assert.equal(percent(0.256), "26%");
    assert.equal(percent(0), "0%");
    assert.equal(percent(1), "100%");
  });
});

describe("seconds and decibels", () => {
  // Reverberation times show two decimals; levels show one.
  it("rounds to the shown places", () => {
    assert.equal(seconds(1.269), "1.27 s");
    assert.equal(decibels(21.63), "21.6 dB");
    assert.equal(decibels(-3), "-3.0 dB");
  });
});

describe("metres and materialLabel", () => {
  // Slider readouts keep the value as set; material ids lose their hyphens.
  it("labels lengths and materials", () => {
    assert.equal(metres(2.4), "2.4 m");
    assert.equal(materialLabel("wool-carpet"), "wool carpet");
    assert.equal(materialLabel("oak"), "oak");
  });
});
