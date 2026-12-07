import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { fmt, holeVerdict, readoutText, visibility, writeReadouts } from "./readouts.js";

describe("fmt", () => {
  // Big numbers lose their decimals, middling ones keep one, and small
  // ones keep two significant figures, so 0.0052 lux reads as 0.0052.
  it("gives sensible significant figures", () => {
    assert.equal(fmt(1230.4), "1230");
    assert.equal(fmt(2.44), "2.4");
    assert.equal(fmt(0.0052), "0.0052");
    assert.equal(fmt(0), "0");
  });

  // A number that is not finite shows as a dash, never "NaN".
  it("shows a dash for a missing number", () => {
    assert.equal(fmt(NaN), "–");
    assert.equal(fmt(Infinity), "–");
  });
});

describe("holeVerdict", () => {
  // Within a factor of about 1.4 of Rayleigh's best hole the picture is
  // as sharp as it can be; much smaller, diffraction blurs it; much
  // larger, the hole's own size does.
  it("compares the hole with Rayleigh's best", () => {
    assert.equal(holeVerdict(2.44, 2.44), "about right");
    assert.equal(holeVerdict(1, 2.44), "too small: diffraction blurs it");
    assert.equal(holeVerdict(20, 2.44), "too big: its own size blurs it");
  });
});

describe("visibility", () => {
  // Above about 3 cd/m² the cones see full colour; down to 0.005 the
  // colours fade as the rods take over; below that only the rods see,
  // in grey; under 10⁻⁵ cd/m² nothing is seen at all.
  it("follows the eye from cones to rods to darkness", () => {
    assert.equal(visibility(100), "bright, full colour");
    assert.equal(visibility(3), "bright, full colour");
    assert.equal(visibility(0.1), "dim, colours fading");
    assert.equal(visibility(0.001), "very dim, colourless");
    assert.equal(visibility(1e-7), "too dark to see");
  });
});

describe("readoutText", () => {
  // The default room, Rayleigh's 2.44 mm hole 3 m from the screen in sun:
  // the readouts carry their units and the verdicts.
  it("writes every obscura readout line with units", () => {
    const t = readoutText({
      holeMm: 2.44, screenM: 3, lux: 5.2e-3, blurMm: 2.5, bestHoleMm: 2.44, fNumber: 1230, screenNits: 1.4e-3,
    });
    assert.deepEqual(t, {
      hole: "2.4 mm (f/1230)",
      screen: "3.00 m",
      lux: "0.0052 lux",
      nits: "0.0014 cd/m² — very dim, colourless",
      blur: "2.5 mm",
      best: "2.4 mm — about right",
    });
  });
});

describe("writeReadouts", () => {
  // Each line lands in the element named r-<key>.
  it("writes each obscura line to its element", () => {
    const els = { "r-hole": {}, "r-lux": {} };
    writeReadouts({ getElementById: (id) => els[id] }, { hole: "1 mm", lux: "2 lux" });
    assert.equal(els["r-hole"].textContent, "1 mm");
    assert.equal(els["r-lux"].textContent, "2 lux");
  });
});
