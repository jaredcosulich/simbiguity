import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { readoutText, readoutVisibility, writeReadouts } from "./readouts.js";

const SAMPLE = {
  species: "starling",
  count: 5000,
  order_phi: 0.8734,
  topological_k: 7,
  mean_speed: 12.46,
  wind_ms: 2.34,
  predator_active: true,
  predator_mode: "pursue",
  agitation: 0.246,
  noise: 0.14,
  heading_deg: 90.0,
};

describe("readoutText", () => {
  // Boids scenes format speed in m/s, topological k as an integer and clamped phi percentage.
  it("formats starling murmuration readouts accurately", () => {
    const t = readoutText(SAMPLE, "murmuration");
    assert.equal(t.species, "starling");
    assert.equal(t.count, "5,000");
    assert.equal(t.phi, "0.873");
    assert.equal(t.phiPercent, "87%");
    assert.equal(t.k, "7");
    assert.equal(t.speed, "12.5 m/s");
    assert.equal(t.wind, "2.3 m/s");
    assert.equal(t.pred, "pursuing");
    assert.equal(t.agit, "25 %");
  });

  // Vicsek scene formats metric radius label and per-step speed units.
  it("formats vicsek metric neighbourhood and per step speed", () => {
    const t = readoutText(
      { ...SAMPLE, species: "vicsek", count: 400, order_phi: 1.2, mean_speed: 0.03, predator_active: false },
      "vicsek",
    );
    assert.equal(t.k, "metric (r = 1)");
    assert.equal(t.speed, "0.03 /step");
    assert.equal(t.phi, "1.000");
    assert.equal(t.phiPercent, "100%");
    assert.equal(t.pred, "off");
  });

  // Steered predator mode reports steered and negative phi clamps safely to zero.
  it("reports steered predator mode and clamps negative phi", () => {
    const t = readoutText(
      { ...SAMPLE, order_phi: -0.2, predator_mode: "steered" },
      "sardines",
    );
    assert.equal(t.pred, "steered");
    assert.equal(t.phi, "0.000");
    assert.equal(t.phiPercent, "0%");
  });
});

describe("readoutVisibility", () => {
  // Each scene displays only its relevant physical readout rows.
  it("toggles scene specific rows for all four scenes", () => {
    assert.deepEqual(readoutVisibility("murmuration"), {
      "row-wind": true,
      "row-pred": true,
      "row-agit": true,
      "row-noise": false,
      "row-heading": false,
    });
    assert.deepEqual(readoutVisibility("sardines"), {
      "row-wind": false,
      "row-pred": true,
      "row-agit": true,
      "row-noise": false,
      "row-heading": false,
    });
    assert.deepEqual(readoutVisibility("vicsek"), {
      "row-wind": false,
      "row-pred": false,
      "row-agit": false,
      "row-noise": true,
      "row-heading": false,
    });
    assert.deepEqual(readoutVisibility("single"), {
      "row-wind": false,
      "row-pred": false,
      "row-agit": false,
      "row-noise": false,
      "row-heading": true,
    });
  });
});

describe("writeReadouts", () => {
  // Writing readouts populates every text node, phi-fill width and hidden state.
  it("populates sidebar text nodes bar width and row visibility", () => {
    const map = new Map();
    for (const id of [
      "r-species",
      "r-count",
      "r-phi",
      "phi-fill",
      "r-k",
      "r-speed",
      "r-wind",
      "r-pred",
      "r-agit",
      "r-noise",
      "r-heading",
      "row-wind",
      "row-pred",
      "row-agit",
      "row-noise",
      "row-heading",
    ]) {
      map.set(id, { textContent: "", hidden: false, style: { width: "" } });
    }
    const doc = { getElementById: (id) => map.get(id) };
    writeReadouts(doc, SAMPLE, "single");

    assert.equal(map.get("r-phi").textContent, "0.873");
    assert.equal(map.get("phi-fill").style.width, "87%");
    assert.equal(map.get("row-heading").hidden, false);
    assert.equal(map.get("row-wind").hidden, true);
    assert.equal(map.get("row-pred").hidden, true);
  });
});
