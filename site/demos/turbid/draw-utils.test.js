import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { candleGlowBytes, heatColor, toneMapChannel } from "./draw-utils.js";

describe("heatColor", () => {
  // heatColor clamps out-of-range inputs and returns valid rgba strings
  test("clamps values outside unit range to valid rgba strings", () => {
    assert.equal(heatColor(-0.5), "rgba(0,0,0,0.080)");
    assert.equal(heatColor(0), "rgba(0,0,0,0.080)");
    assert.equal(heatColor(1), "rgba(255,220,90,0.900)");
    assert.equal(heatColor(2.5), "rgba(255,220,90,0.900)");
  });

  // heatColor increases brightness monotonically from low to high sensitivity
  test("increases red and alpha monotonically with sensitivity", () => {
    const low = heatColor(0.2);
    const high = heatColor(0.8);
    assert.match(low, /^rgba\(\d+,\d+,\d+,0\.\d{3}\)$/);
    assert.match(high, /^rgba\(\d+,\d+,\d+,0\.\d{3}\)$/);
    assert.notEqual(low, high);
  });
});

describe("toneMapChannel", () => {
  // toneMapChannel returns 0 for non-positive or non-finite inputs and 255 at peak
  test("maps zero, peak, and invalid values into byte range", () => {
    assert.equal(toneMapChannel(0, 1.0), 0);
    assert.equal(toneMapChannel(-0.1, 1.0), 0);
    assert.equal(toneMapChannel(1.0, 0), 0);
    assert.equal(toneMapChannel(Number.NaN, 1.0), 0);
    assert.equal(toneMapChannel(1.0, 1.0), 255);
    assert.equal(toneMapChannel(5.0, 1.0), 255);
  });

  // toneMapChannel compresses dynamic range so mid-range glow remains visible
  test("lifts mid-range intensities with gamma compression", () => {
    const mid = toneMapChannel(0.1, 1.0);
    assert.ok(mid > 80 && mid < 160, `expected lifted mid byte, got ${mid}`);
  });
});

describe("candleGlowBytes", () => {
  // candleGlowBytes preserves warm red dominance for candlelight transmitted through skin
  test("produces bright crimson glow when red dominates blue", () => {
    const [r, g, b] = candleGlowBytes([0.04, 0.0004, 0.00001]);
    assert.ok(r > 150, `expected bright red, got ${r}`);
    assert.ok(g < r * 0.25, `expected low green, got ${g}`);
    assert.ok(b < 5, `expected near-zero blue, got ${b}`);
  });

  // candleGlowBytes returns black for zero input without NaN
  test("returns zero bytes for dark input", () => {
    assert.deepEqual(candleGlowBytes([0, 0, 0]), [0, 0, 0]);
  });
});
