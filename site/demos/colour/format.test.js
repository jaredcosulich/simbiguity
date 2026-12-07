import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { curveTop, markOffset, percent, recipeText } from "./format.js";

describe("percent", () => {
  // Fractions become whole per cents, rounded to the nearest.
  it("rounds a fraction to a whole per cent", () => {
    assert.equal(percent(0), 0);
    assert.equal(percent(0.456), 46);
    assert.equal(percent(0.9), 90);
    assert.equal(percent(1), 100);
  });
});

describe("recipeText", () => {
  // A recipe reads like a painter's note: each pigment and its share.
  it("joins pigments and their shares", () => {
    const recipe = [{ name: "Ultramarine", percent: 12.5 }, { name: "Chalk", percent: 40 }];
    assert.equal(recipeText(recipe), "Ultramarine 12.5 %, Chalk 40 %");
  });

  // No pigments, no words.
  it("is empty for an empty recipe", () => {
    assert.equal(recipeText([]), "");
  });
});

describe("markOffset", () => {
  // A mark half way along sits at 50 %; labels drop a row each time and
  // start again after three, so neighbours do not overlap.
  it("places marks along and staggers them down", () => {
    assert.deepEqual(markOffset(0.5, 0), { left: "50%", top: "0rem" });
    assert.equal(markOffset(0, 1).top, "1.9rem");
    assert.equal(markOffset(0, 3).top, "0rem");
  });
});

describe("curveTop", () => {
  // The scale is 10 % above the highest value, so the top curve has room.
  it("leaves a margin above the highest value", () => {
    assert.ok(Math.abs(curveTop([{ values: [0.2, 0.6] }, { values: [0.4] }]) - 0.66) < 1e-12);
  });

  // A near-black curve is not stretched to fill the chart: the scale never
  // drops below 0.055.
  it("keeps a floor for dark curves", () => {
    assert.ok(Math.abs(curveTop([{ values: [0.01, 0.02] }]) - 0.055) < 1e-12);
  });
});
