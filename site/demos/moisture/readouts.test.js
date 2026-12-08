import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { readoutText, readoutVisibility, writeReadouts } from "./readouts.js";

const SAMPLE = {
  time_s: 650,
  material: "cotton",
  porosity_pct: 68,
  sorptivity_mm_sqrt_s: 0.45,
  es_kpa: 2.643,
  vpd_kpa: 1.586,
  absorbed_ul: 3.125,
  surface_ul: 0.0,
  ring_ratio: 9.99,
  grain_aspect: 1.85,
  mean_sat_pct: 8.5,
  cold_sat_pct: 78.3,
};

describe("readoutText", () => {
  // Cloth readouts format porosity, sorptivity, Magnus VPD and coffee-ring ratio.
  it("formats cloth scene readouts including ring ratio", () => {
    const t = readoutText(SAMPLE, "cloth");
    assert.equal(t.time, "10.8 min");
    assert.equal(t.material, "cotton");
    assert.equal(t.porous, "68 % · 0.45 mm/√s");
    assert.equal(t.es, "2.643 kPa");
    assert.equal(t.vpd, "1.586 kPa");
    assert.equal(t.absorbed, "3.125 µL");
    assert.equal(t.surface, "0.000 µL");
    assert.equal(t.ring, "9.99×");
    assert.equal(t.grain, undefined);
    assert.equal(t.warm, undefined);
  });

  // Non-porous glass reports zero porosity explicitly and omits porous scene extras.
  it("formats non porous glass readouts", () => {
    const t = readoutText(
      { ...SAMPLE, time_s: 5, material: "glass", porosity_pct: 0, sorptivity_mm_sqrt_s: 0, absorbed_ul: 0, surface_ul: 44.0 },
      "glass",
    );
    assert.equal(t.time, "5.0 s");
    assert.equal(t.porous, "Non-porous (0 %)");
    assert.equal(t.absorbed, "0.000 µL");
    assert.equal(t.surface, "44.000 µL");
    assert.equal(t.ring, undefined);
  });

  // Paper includes grain aspect and plaster includes warm and cold wall saturation.
  it("includes grain aspect for paper and wall saturations for plaster", () => {
    assert.equal(readoutText(SAMPLE, "paper").grain, "1.85×");
    const p = readoutText(SAMPLE, "plaster");
    assert.equal(p.warm, "8.5 %");
    assert.equal(p.cold, "78.3 %");
  });
});

describe("readoutVisibility", () => {
  // Each scene shows only its matching diagnostic rows and hides the others.
  it("shows only the active scene diagnostic rows", () => {
    assert.equal(readoutVisibility("cloth")["row-ring"], true);
    assert.equal(readoutVisibility("cloth")["row-grain"], false);
    assert.equal(readoutVisibility("paper")["row-grain"], true);
    assert.equal(readoutVisibility("paper")["row-warm"], false);
    assert.equal(readoutVisibility("plaster")["row-warm"], true);
    assert.equal(readoutVisibility("plaster")["row-cold"], true);
    assert.equal(readoutVisibility("glass")["row-ring"], false);
    assert.equal(readoutVisibility("glass")["row-grain"], false);
    assert.equal(readoutVisibility("glass")["row-warm"], false);
  });
});

describe("writeReadouts", () => {
  // Every readout string lands in r-<key> and non-matching rows are marked hidden.
  it("writes readout values and toggles row hidden flags", () => {
    const els = {};
    const doc = { getElementById: (id) => (els[id] ??= { textContent: "", hidden: false }) };
    writeReadouts(doc, SAMPLE, "plaster");
    assert.equal(els["r-warm"].textContent, "8.5 %");
    assert.equal(els["r-cold"].textContent, "78.3 %");
    assert.equal(els["row-warm"].hidden, false);
    assert.equal(els["row-cold"].hidden, false);
    assert.equal(els["why-plaster"].hidden, false);
    assert.equal(els["row-ring"].hidden, true);
    assert.equal(els["row-grain"].hidden, true);
  });
});
