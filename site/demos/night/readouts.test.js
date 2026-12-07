import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { clock, fmt, readoutText, regime, writeReadouts } from "./readouts.js";

describe("fmt", () => {
  // Big numbers lose their decimals, middling ones keep one, small ones
  // keep two significant figures, so starlight's 0.0042 is not shown as 0.
  it("keeps sensible significant figures", () => {
    assert.equal(fmt(500), "500");
    assert.equal(fmt(27.31), "27.3");
    assert.equal(fmt(0.0042), "0.0042");
    assert.equal(fmt(0.5), "0.50");
  });

  // A missing number shows as a dash, never "NaN".
  it("shows a dash for a non-number", () => {
    assert.equal(fmt(NaN), "–");
    assert.equal(fmt(Infinity), "–");
  });
});

describe("regime", () => {
  // The three kinds of vision, by how much of it is cones.
  it("names photopic, scotopic and mesopic vision", () => {
    assert.equal(regime(1), "Photopic: cones only");
    assert.equal(regime(0), "Scotopic: rods only");
    assert.equal(regime(0.42), "Mesopic: 42 % cones");
  });
});

describe("clock", () => {
  // Under a minute in seconds; after it, minutes and two-digit seconds.
  it("shows seconds and minutes", () => {
    assert.equal(clock(0), "0 s");
    assert.equal(clock(45.9), "45 s");
    assert.equal(clock(125), "2 min 05 s");
  });
});

describe("readoutText", () => {
  const r = { mode: "hall", lux: 0.1, adaptation: 0.004, cones: 0, redColour: 0.07, acuity: 5.3, seconds: 30, vision: true };

  // Seen by an eye in the hall walk: every line filled, the clock running.
  it("writes every night readout line", () => {
    assert.deepEqual(readoutText(r), {
      light: "0.10 lux",
      adapted: "0.0040 cd/m²",
      regime: "Scotopic: rods only",
      red: "7 %",
      acuity: "5 cycles/°",
      time: "30 s",
    });
  });

  // Seen by a camera, colour and detail are not the eye's, so they say
  // so; outside the hall walk there is no clock.
  it("marks camera readouts and hides the clock outside the hall", () => {
    const t = readoutText({ ...r, mode: "chart", vision: false });
    assert.equal(t.red, "100 % (camera)");
    assert.equal(t.acuity, "– (camera)");
    assert.equal(t.time, "–");
  });
});

describe("writeReadouts", () => {
  // Each line lands in the element named after it.
  it("writes each line into its r- element", () => {
    const els = { "r-light": {}, "r-time": {} };
    writeReadouts({ getElementById: (id) => els[id] }, { light: "5 lux", time: "1 s" });
    assert.equal(els["r-light"].textContent, "5 lux");
    assert.equal(els["r-time"].textContent, "1 s");
  });
});
