import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatLuminance } from "./exposure-format.js";

describe("formatLuminance", () => {
  // Moonlight and sub-0.1 cd/m² adaptation levels keep three decimal places so slow dark adaptation is readable.
  it("formats sub-tenth moonlight luminance with three decimals", () => {
    assert.equal(formatLuminance(0.015), "0.015 cd/m²");
    assert.equal(formatLuminance(0.0994), "0.099 cd/m²");
  });

  // Interior lamplight luminance between 0.1 and 10 cd/m² displays two decimal places.
  it("formats interior luminance with two decimals", () => {
    assert.equal(formatLuminance(0.1), "0.10 cd/m²");
    assert.equal(formatLuminance(2.345), "2.35 cd/m²");
    assert.equal(formatLuminance(9.99), "9.99 cd/m²");
  });

  // Bright indoor and outdoor luminance at or above 10 cd/m² displays one decimal place.
  it("formats bright luminance with one decimal", () => {
    assert.equal(formatLuminance(10), "10.0 cd/m²");
    assert.equal(formatLuminance(125.44), "125.4 cd/m²");
  });

  // Non-positive, NaN, infinite, or missing values render an en-dash placeholder.
  it("returns an en-dash for non-positive or non-finite inputs", () => {
    assert.equal(formatLuminance(0), "–");
    assert.equal(formatLuminance(-1.5), "–");
    assert.equal(formatLuminance(Number.NaN), "–");
    assert.equal(formatLuminance(Number.POSITIVE_INFINITY), "–");
    assert.equal(formatLuminance(undefined), "–");
  });
});
