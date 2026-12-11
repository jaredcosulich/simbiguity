import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { readoutTexts, writeReadouts } from "./readouts.js";

const r = {
  x: -6.04, y: 2.0012, z: -1.55, yaw: 0, pitch: 0,
  grounded: true, speed: 1.4, verticalSpeed: 0, slope: 0.2,
  target: 3, targetDistance: 4.567,
  moving: 0, asleep: 25, rampFriction: 0.498, rampCrateSpeed: 0,
  ev100: 11.4, adaptationLuminance: 48.2,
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
      "r-props": "0 moving, 25 asleep",
      "r-ramp-mu": "0.50 > 0.36",
      "r-ramp-crate": "at rest",
      "r-ev": "EV 11.4",
      "r-adapt": "48.2 cd/m²",
    });
  });

  // Soak the ramp and its grip drops below tan 20°, so the comparison
  // flips and the crate is reported sliding with its speed.
  it("shows the ramp crate sliding once grip is below tan 20", () => {
    const t = readoutTexts({ ...r, moving: 1, asleep: 24, rampFriction: 0.299, rampCrateSpeed: 0.6 }, "");
    assert.equal(t["r-props"], "1 moving, 24 asleep");
    assert.equal(t["r-ramp-mu"], "0.30 < 0.36");
    assert.equal(t["r-ramp-crate"], "sliding, 0.60 m/s");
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
