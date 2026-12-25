import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  defaultSceneState,
  formatDayOfYear,
  hashFromState,
  isFallScene,
  SCENE_META,
  stateFromHash,
} from "./state.js";

describe("defaultSceneState", () => {
  // Returns preset defaults for every known scene slug and falls back to field-oak for unknown values.
  it("returns scene defaults and falls back to field-oak for unknown slugs", () => {
    for (const slug of Object.keys(SCENE_META)) {
      const s = defaultSceneState(slug);
      assert.equal(s.scene, slug);
      assert.equal(s.species, SCENE_META[slug].species);
      assert.equal(s.age, SCENE_META[slug].age);
      assert.equal(s.still, false);
    }
    const fallback = defaultSceneState("nonexistent");
    assert.equal(fallback.scene, "field-oak");
    assert.equal(fallback.species, "oak");
  });
});

describe("stateFromHash and hashFromState", () => {
  // Parses valid overrides from URL hash parameters and ignores out-of-range or unknown values.
  it("parses valid hash overrides and ignores invalid values", () => {
    const s = stateFromHash("#scene=birch-seasons&species=maple&comp=pair&age=24&doy=120&temp=14.5&hour=11.5&wind=8.5&still=1");
    assert.equal(s.scene, "birch-seasons");
    assert.equal(s.species, "maple");
    assert.equal(s.competition, "pair");
    assert.equal(s.age, 24);
    assert.equal(s.doy, 120);
    assert.equal(s.temp, 14.5);
    assert.equal(s.hour, 11.5);
    assert.equal(s.wind, 8.5);
    assert.equal(s.still, true);

    const clamped = stateFromHash("#scene=field-oak&species=bogus&comp=bogus&age=999&doy=0&temp=999&hour=2&wind=99");
    assert.equal(clamped.species, "oak");
    assert.equal(clamped.competition, "alone");
    assert.equal(clamped.age, 50);
    assert.equal(clamped.doy, 185);
    assert.equal(clamped.temp, 22);
    assert.equal(clamped.hour, 14.2);
    assert.equal(clamped.wind, 0);
  });

  // Serializes only non-default fields into a compact URL hash that round-trips cleanly.
  it("omits default parameters and round-trips modified states", () => {
    assert.equal(hashFromState(defaultSceneState("autumn-maple")), "#scene=autumn-maple");
    assert.equal(hashFromState(defaultSceneState("birch-breeze")), "#scene=birch-breeze");
    assert.equal(defaultSceneState("storm-sapling").wind, 24);
    assert.equal(defaultSceneState("meadow-gusts").wind, 7.5);
    const custom = {
      ...defaultSceneState("field-oak"),
      species: "pine",
      age: 18,
      competition: "stand",
      doy: 345,
      temp: 2.0,
      hour: 9.5,
      wind: 14.5,
      drought: 0.75,
      still: true,
    };
    const hash = hashFromState(custom);
    assert.deepEqual(stateFromHash(hash), custom);

    assert.equal(defaultSceneState("root-drought").drought, 0.95);
    assert.equal(defaultSceneState("root-competition").competition, "pair");
    assert.equal(stateFromHash("#scene=root-taproot&drought=0.6").drought, 0.6);
  });

  // Identifies autumn fall scenes and round-trips fall mode and probe kind hash overrides.
  it("recognizes fall scenes and round-trips fall mode and probe hash params", () => {
    assert.equal(isFallScene("autumn-fall"), true);
    assert.equal(isFallScene("samara-dispersal"), true);
    assert.equal(isFallScene("field-oak"), false);

    const parsed = stateFromHash("#scene=autumn-fall&fall=compare&probe=heavy-leaf&wind=5.5&still=1");
    assert.equal(parsed.scene, "autumn-fall");
    assert.equal(parsed.fallMode, "compare");
    assert.equal(parsed.probeKind, "heavy-leaf");
    assert.equal(parsed.wind, 5.5);
    assert.equal(parsed.still, true);
    assert.deepEqual(stateFromHash(hashFromState(parsed)), parsed);
    assert.equal(hashFromState(defaultSceneState("samara-dispersal")), "#scene=samara-dispersal");
  });

  // Parses, clamps, and round-trips cut-trunk parameters for view, drought window, severity, and shift.
  it("parses clamps and round-trips cut-trunk hash parameters", () => {
    const def = defaultSceneState("cut-trunk");
    assert.equal(hashFromState(def), "#scene=cut-trunk");
    const custom = {
      ...def,
      species: "pine",
      trunkView: "cross-date",
      droughtStart: 55,
      droughtSeverity: 0.6,
      sampleShift: 30,
    };
    assert.deepEqual(stateFromHash(hashFromState(custom)), custom);

    const invalid = stateFromHash("#scene=cut-trunk&view=bogus&drought=200&sev=5&shift=99");
    assert.equal(invalid.trunkView, "end-grain");
    assert.equal(invalid.droughtStart, 40);
    assert.equal(invalid.droughtSeverity, 0.85);
    assert.equal(invalid.sampleShift, 24);
  });
  // Parses, clamps, and round-trips optional camera distance overrides in the URL hash.
  it("parses clamps and round-trips dist hash parameter", () => {
    const def = defaultSceneState("meadow-gusts");
    assert.equal(def.dist, null);
    assert.equal(hashFromState(def), "#scene=meadow-gusts");

    const far = stateFromHash("#scene=meadow-gusts&dist=80&still=1");
    assert.equal(far.dist, 80);
    assert.equal(far.still, true);
    assert.equal(hashFromState(far), "#scene=meadow-gusts&still=1&dist=80.0");
    assert.deepEqual(stateFromHash(hashFromState(far)), far);

    assert.equal(stateFromHash("#scene=meadow-gusts&dist=1").dist, null);
    assert.equal(stateFromHash("#scene=meadow-gusts&dist=500").dist, null);
    assert.equal(stateFromHash("#scene=meadow-gusts&dist=abc").dist, null);
  });
});

describe("formatDayOfYear", () => {
  // Formats calendar boundaries across the year and clamps out-of-range days cleanly.
  it("formats calendar dates and clamps below 1 or above 365", () => {
    assert.equal(formatDayOfYear(1), "Jan 1");
    assert.equal(formatDayOfYear(32), "Feb 1");
    assert.equal(formatDayOfYear(185), "Jul 4");
    assert.equal(formatDayOfYear(365), "Dec 31");
    assert.equal(formatDayOfYear(-5), "Jan 1");
    assert.equal(formatDayOfYear(999), "Dec 31");
  });
});
