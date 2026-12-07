import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { readoutText, writeReadouts } from "./readouts.js";

describe("readoutText", () => {
  // The hallway's fog, σ = 0.1 per metre: Beer–Lambert lets e^−1, about
  // 36.8 %, through ten metres, and a dark door fades to 2 % contrast at
  // ln 50 / 0.1 ≈ 39 m.
  it("describes hallway fog with Beer–Lambert numbers", () => {
    assert.deepEqual(
      readoutText({ room: "hallway", air: true, extinction: 0.1, through10m: Math.exp(-1), visibility: Math.log(50) / 0.1, motes: 0 }),
      { medium: "Fog", extinction: "0.100 per metre", through: "36.8 %", visibility: "39 m", motes: "–" },
    );
  });

  // The sunbeam room counts its dust motes; a room without motes shows a
  // dash instead of a zero.
  it("counts the sunbeam motes", () => {
    const t = readoutText({ room: "sunbeam", air: true, extinction: 0.02, through10m: 0.8187, visibility: 195.6, motes: 400 });
    assert.equal(t.medium, "Dusty air");
    assert.equal(t.motes, "400");
  });

  // With the air switched off the readouts describe what is on screen,
  // perfectly clear air, while still naming what was switched off.
  it("shows clear-air values when the air is off", () => {
    assert.deepEqual(
      readoutText({ room: "study", air: false, extinction: 0.05, through10m: 0.6, visibility: 78, motes: 0 }),
      { medium: "Clear air (tobacco smoke off)", extinction: "0 per metre", through: "100 %", visibility: "unlimited", motes: "–" },
    );
  });

  // Air that takes nothing away has no visibility limit: an infinite
  // distance reads as "unlimited", never as "Infinity m".
  it("reads infinite visibility as unlimited", () => {
    const t = readoutText({ room: "attic", air: true, extinction: 0, through10m: 1, visibility: Infinity, motes: 0 });
    assert.equal(t.visibility, "unlimited");
    assert.equal(t.medium, "Air");
  });
});

describe("writeReadouts", () => {
  // Each line lands in the element named r-<key>.
  it("writes each air readout into its element", () => {
    const els = {};
    const doc = { getElementById: (id) => (els[id] ??= { textContent: "" }) };
    writeReadouts(doc, { medium: "Fog", through: "36.8 %" });
    assert.equal(els["r-medium"].textContent, "Fog");
    assert.equal(els["r-through"].textContent, "36.8 %");
  });
});
