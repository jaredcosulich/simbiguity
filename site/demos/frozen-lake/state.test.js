import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns default black-ice preset state on empty or unknown URL hashes.
  it("defaults to black-ice preset on empty or invalid hash", () => {
    const def = stateFromHash("");
    assert.equal(def.preset, "black-ice");
    assert.equal(def.temp, PRESET_INFO["black-ice"].defaultTemp);
    assert.equal(def.salinity, 0.0);
    assert.equal(def.still, false);
    assert.equal(stateFromHash("#preset=nonexistent").preset, "black-ice");
  });

  // Parses and clamps weather, salinity, thickness, snowDepth, days, load, speed, and still flags.
  it("parses and clamps weather salinity thickness snowDepth days and load", () => {
    const parsed = stateFromHash(
      "#preset=polar-sea&temp=-99&wind=99&snow=99&salinity=99&thickness=100&snowDepth=99&days=120&load=truck&speed=50&still=1",
    );
    assert.deepEqual(parsed, {
      preset: "polar-sea",
      temp: -35,
      wind: 20,
      snow: 20,
      salinity: 40,
      load: "truck",
      speed: 10,
      thickness: 60,
      snowDepth: 50,
      days: 60,
      still: true,
    });
  });

  // Falls back to preset default load when an unrecognized load slug is passed.
  it("ignores unknown load names and uses preset default", () => {
    const s = stateFromHash("#preset=safe-load&load=tank");
    assert.equal(s.load, PRESET_INFO["safe-load"].defaultLoad);
    assert.equal(s.thickness, PRESET_INFO["safe-load"].defaultThickness);
  });
});

describe("hashFromState", () => {
  // Emits compact preset-only hash for default state and round-trips customized values.
  it("encodes compact defaults and round-trips customized frozen-lake state", () => {
    assert.equal(hashFromState(stateFromHash("")), "#preset=black-ice");

    const custom = {
      preset: "snow-flood",
      temp: -16.5,
      wind: 8.5,
      snow: 6.5,
      salinity: 12.0,
      load: "car",
      speed: 2.5,
      thickness: 22.0,
      snowDepth: 14.0,
      days: 0,
      still: true,
    };
    const encoded = hashFromState(custom);
    assert.ok(encoded.startsWith("#preset=snow-flood"));
    assert.deepEqual(stateFromHash(encoded), custom);
  });
});
