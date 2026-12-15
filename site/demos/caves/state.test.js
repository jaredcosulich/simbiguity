import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns default hillside preset parameters for empty or unknown hash values.
  it("defaults to hillside preset state on empty or invalid hash", () => {
    assert.deepEqual(stateFromHash(""), {
      preset: "hillside",
      rain: PRESET_INFO.hillside.defaultRain,
      wellRate: PRESET_INFO.hillside.defaultWell,
      soilPco2: PRESET_INFO.hillside.defaultSoilPco2,
      cavePco2: PRESET_INFO.hillside.defaultCavePco2,
      years: 0,
      still: false,
    });
    assert.equal(stateFromHash("#preset=unknown").preset, "hillside");
    assert.equal(stateFromHash("#scene=chamber").preset, "chamber");
  });

  // Parses and clamps rainfall, pumping rate, soil and cave PCO2, years, and still flag.
  it("parses and clamps hydrology chemistry years and still parameters", () => {
    assert.deepEqual(
      stateFromHash(
        "#preset=karst&rain=9999&wellRate=-5&soilPco2=0.9&cavePco2=0.00001&years=99999&still=1",
      ),
      {
        preset: "karst",
        rain: 2500,
        wellRate: 0,
        soilPco2: 0.06,
        cavePco2: 0.0003,
        years: 20000,
        still: true,
      },
    );
    assert.deepEqual(
      stateFromHash("#preset=well&rain=-10&wellRate=80&soilPco2=0.0001&cavePco2=0.5&years=-1"),
      {
        preset: "well",
        rain: 0,
        wellRate: 40,
        soilPco2: 0.0004,
        cavePco2: 0.06,
        years: 0,
        still: false,
      },
    );
  });
});

describe("hashFromState", () => {
  // Emits compact default preset hash and round-trips customized caves state.
  it("encodes compact defaults and round-trips customized state", () => {
    assert.equal(hashFromState(stateFromHash("")), "#preset=hillside");
    const custom = {
      preset: "chamber",
      rain: 920,
      wellRate: 4.5,
      soilPco2: 0.024,
      cavePco2: 0.0035,
      years: 3000,
      still: true,
    };
    const encoded = hashFromState(custom);
    assert.ok(encoded.startsWith("#preset=chamber"));
    assert.deepEqual(stateFromHash(encoded), custom);
  });
});
