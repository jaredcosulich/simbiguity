import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { readoutTexts, writeReadouts } from "./readouts.js";

const r = {
  x: -6.04, y: 2.0012, z: -1.55, yaw: 0, pitch: 0,
  grounded: true, speed: 1.4, verticalSpeed: 0, slope: 0.2,
  target: 3, targetDistance: 4.567,
};

describe("readoutTexts", () => {
  // Standing on the landing 2 m up: heights to the centimetre, positions
  // to the decimetre, and what is under the crosshair with its distance.
  it("describes a walker on the ground", () => {
    assert.deepEqual(readoutTexts(r, "Landing (a 2 m ledge)"), {
      "r-feet": "2.00 m",
      "r-where": "-6.0, -1.6",
      "r-ground": "on the ground",
      "r-speed": "1.40 m/s",
      "r-fall": "0.00 m/s",
      "r-slope": "0°",
      "r-target": "Landing (a 2 m ledge)",
      "r-distance": "4.57 m",
    });
  });

  // In the air there is no slope underfoot, and looking at the sky there is
  // nothing to name or measure.
  it("dashes what does not apply", () => {
    const t = readoutTexts({ ...r, grounded: false, verticalSpeed: -9.807 }, "");
    assert.equal(t["r-ground"], "in the air");
    assert.equal(t["r-fall"], "-9.81 m/s");
    assert.equal(t["r-slope"], "–");
    assert.equal(t["r-target"], "nothing");
    assert.equal(t["r-distance"], "–");
  });
});

describe("writeReadouts", () => {
  // Each text lands in the element with its id; a missing element is skipped.
  it("writes texts into elements by id", () => {
    const els = { "r-feet": {} };
    writeReadouts({ getElementById: (id) => els[id] ?? null }, { "r-feet": "1.00 m", "r-gone": "x" });
    assert.equal(els["r-feet"].textContent, "1.00 m");
  });
});
