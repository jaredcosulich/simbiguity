import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  findTallestTreeId,
  formatHoverHint,
  formatPlantInspection,
  formatStandReadouts,
  SPECIES_META,
  STACK_ORDER,
} from "./readouts.js";

describe("formatStandReadouts", () => {
  // Returns null for missing or null raw readout objects.
  it("returns null when readout input is missing", () => {
    assert.equal(formatStandReadouts(null), null);
    assert.equal(formatStandReadouts(undefined), null);
  });

  // Formats typical mature forest readouts including percentages, slope, and last felled tree.
  it("formats mature forest readouts with slope and felled tree details", () => {
    const out = formatStandReadouts({
      year: 300,
      treeCount: 112,
      densityHa: 311.4,
      totalBa: 42.34,
      pioneerStemShare: 0.124,
      tolerantBaShare: 0.791,
      meanFloorLight: 0.086,
      meanLai: 5.25,
      maxHeightM: 38.4,
      maxDbhCm: 92.2,
      meanMassKg: 482.7,
      fallenCount: 19,
      yodaSlope: -1.42,
      lastFelledId: 240,
      lastFelledSpecies: "Beech",
      lastFelledHeightM: 36.5,
      lastFelledDbhCm: 88.4,
      lastFelledAge: 215,
    });
    assert.equal(out.year, "Year 300");
    assert.equal(out.stems, "112 (311 / ha)");
    assert.equal(out.totalBa, "42.3 m²/ha");
    assert.equal(out.pioneerShare, "12%");
    assert.equal(out.tolerantShare, "79%");
    assert.equal(out.floorLight, "9% (LAI 5.25)");
    assert.equal(out.tallest, "38.4 m · 92 cm DBH");
    assert.equal(out.meanMass, "482.7 kg/tree");
    assert.equal(out.fallen, "19 logs");
    assert.equal(out.yoda, "-1.42 (theory −1.50)");
    assert.equal(out.lastFelled, "Beech #240 (36.5 m, 88 cm, age 215 yr)");
  });

  // Shows canopy closing placeholder when Yoda slope is near zero and default prompt when no tree felled.
  it("uses placeholder strings when slope is zero and no tree is felled", () => {
    const out = formatStandReadouts({
      year: 5,
      treeCount: 10,
      densityHa: 28,
      totalBa: 0.4,
      pioneerStemShare: 0.8,
      tolerantBaShare: 0.1,
      meanFloorLight: 0.9,
      meanLai: 0.2,
      maxHeightM: 4.0,
      maxDbhCm: 6.0,
      meanMassKg: 2.5,
      fallenCount: 0,
      yodaSlope: 0,
      lastFelledId: 0,
    });
    assert.equal(out.yoda, "canopy closing…");
    assert.equal(out.lastFelled, "Click any tree on canvas to fell");
    assert.equal(SPECIES_META.length, 7);
    assert.equal(STACK_ORDER.length, 5);
  });
});

describe("formatPlantInspection", () => {
  // Returns the default instruction prompt when no inspection object is provided.
  it("returns default instruction prompt when info is null", () => {
    assert.match(formatPlantInspection(null), /Forest::to_plant/);
  });

  // Summarizes expanded 3D branch and leaf counts for an inspected tree.
  it("formats tree age dbh branches and leaves summary", () => {
    const text = formatPlantInspection({
      species: "Beech",
      id: 240,
      birthYear: 85,
      ageYears: 215,
      dbhCm: 88.2,
      light: 0.94,
      plantBranches: 339,
      plantLeaves: 862,
      plantHeightM: 18.4,
      plantCrownM: 9.2,
    });
    assert.match(text, /Beech #240/);
    assert.match(text, /339 woody branches, 862 golden-angle leaves/);
  });
});

describe("findTallestTreeId", () => {
  // Returns 0 for empty, null, or shorter-than-stride instance buffers.
  it("returns zero for empty or malformed instance buffers", () => {
    assert.equal(findTallestTreeId(null), 0);
    assert.equal(findTallestTreeId(new Float32Array(0)), 0);
    assert.equal(findTallestTreeId(new Float32Array(5)), 0);
  });

  // Selects the unique ID of the tallest tree from packed stride-10 records.
  it("selects id of tallest tree in stride ten buffer", () => {
    const buf = new Float32Array([
      10, 10, 20, 14.5, 2.5, 6.0, 1, 0.8, 25, 101,
      20, 20, 75, 36.2, 6.4, 12.0, 6, 0.95, 190, 240,
      30, 30, 35, 21.0, 4.0, 8.0, 3, 0.6, 55, 305,
    ]);
    assert.equal(findTallestTreeId(buf), 240);
  });
});

describe("formatHoverHint", () => {
  // Shows mode-appropriate guidance for orbit, fell, storm, and hovered tree telemetry.
  it("formats orbit fell storm guidance and hovered tree telemetry", () => {
    assert.match(formatHoverHint(null, "orbit"), /Drag to orbit/);
    assert.match(formatHoverHint(null, "fell"), /Fell-tree tool active/);
    assert.match(formatHoverHint(null, "storm"), /Drop-storm tool active/);
    const msg = formatHoverHint({ id: 42, height: 28.4, dbh: 64.6, light: 0.78 });
    assert.match(msg, /#42/);
    assert.match(msg, /28\.4 m/);
    assert.match(msg, /DBH 65 cm/);
    assert.match(msg, /light 78%/);
  });
});
