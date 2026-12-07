import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { seedFromInput } from "./seed.js";

describe("seedFromInput", () => {
  // The page's own seed reads back as the number it shows.
  it("reads a whole number", () => {
    assert.equal(seedFromInput("216"), 216);
    assert.equal(seedFromInput(" 56 "), 56);
  });

  // Zero is a seed like any other, and so is the largest u32.
  it("accepts zero and the largest seed", () => {
    assert.equal(seedFromInput("0"), 0);
    assert.equal(seedFromInput("4294967295"), 4294967295);
  });

  // An emptied box is not seed 0: it leaves the day alone.
  it("ignores an empty box", () => {
    assert.equal(seedFromInput(""), null);
    assert.equal(seedFromInput("   "), null);
  });

  // Negative numbers, fractions and words are not seeds.
  it("ignores negatives, fractions and words", () => {
    assert.equal(seedFromInput("-1"), null);
    assert.equal(seedFromInput("1.5"), null);
    assert.equal(seedFromInput("storm"), null);
  });

  // A seed past 2^32 - 1 would wrap in the bridge, so it is refused.
  it("ignores a seed too big for the bridge", () => {
    assert.equal(seedFromInput("4294967296"), null);
  });
});
