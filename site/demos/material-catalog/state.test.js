// Unit tests for site/demos/material-catalog/state.js: URL-hash parsing,
// encoding, colour conversions, physical derived quantities, and sorting.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DEFAULT_COMPARE,
  DEFAULT_STATE,
  fresnelF0,
  hashFromState,
  linearChannelToSrgbByte,
  linearLuminance,
  linearRgbToHex,
  materialCategory,
  meanAbsorption,
  slipStoppingDistanceM,
  stateFromHash,
  thermalDiffusivityMm2PerS,
  transmissionLossDb,
  uniqueSourceKeys,
} from "./state.js";

describe("stateFromHash", () => {
  // Returns the default state when the hash is empty or missing.
  it("returns defaults for empty or missing hash", () => {
    assert.deepEqual(stateFromHash(""), { ...DEFAULT_STATE, compare: [...DEFAULT_COMPARE] });
    assert.deepEqual(stateFromHash(null), { ...DEFAULT_STATE, compare: [...DEFAULT_COMPARE] });
  });

  // Parses valid scene, filter, compare trio, floor, finish, and clamped wetness parameters.
  it("parses valid parameters and clamps wetness", () => {
    assert.deepEqual(
      stateFromHash("#scene=floor&filter=wood&compare=oak,slate,copper&floor=marble&finish=varnished&wetness=140"),
      {
        scene: "floor",
        filter: "wood",
        compare: ["oak", "slate", "copper"],
        floor: "marble",
        finish: "varnished",
        wetness: 100,
      },
    );
    assert.equal(stateFromHash("#wetness=-25").wetness, 0);
    assert.equal(stateFromHash("#wetness=abc").wetness, DEFAULT_STATE.wetness);
  });

  // Falls back to defaults when scene, filter, finish, or compare length are invalid.
  it("ignores invalid enum values and malformed compare lists", () => {
    const parsed = stateFromHash("#scene=bogus&filter=nope&finish=wax&compare=oak,marble&floor=");
    assert.equal(parsed.scene, "catalog");
    assert.equal(parsed.filter, "all");
    assert.equal(parsed.finish, "raw");
    assert.deepEqual(parsed.compare, [...DEFAULT_COMPARE]);
    assert.equal(parsed.floor, "oak");
  });
});

describe("hashFromState", () => {
  // Emits an empty hash when all fields match defaults and serializes only non-default overrides.
  it("omits defaults and round-trips custom state", () => {
    assert.equal(hashFromState({ ...DEFAULT_STATE, compare: [...DEFAULT_COMPARE] }), "");
    const custom = {
      scene: "compare",
      filter: "metal",
      compare: ["copper", "gold", "iron"],
      floor: "slate",
      finish: "polished",
      wetness: 45,
    };
    const encoded = hashFromState(custom);
    assert.ok(encoded.startsWith("#"));
    assert.deepEqual(stateFromHash(encoded), custom);
  });
});

describe("linearChannelToSrgbByte", () => {
  // Converts endpoints, linear toe, mid-grey gamma curve, and clamped out-of-range values.
  it("encodes linear channels to sRGB bytes with clamping", () => {
    assert.equal(linearChannelToSrgbByte(0), 0);
    assert.equal(linearChannelToSrgbByte(1), 255);
    assert.equal(linearChannelToSrgbByte(-0.5), 0);
    assert.equal(linearChannelToSrgbByte(2.5), 255);
    assert.equal(linearChannelToSrgbByte(0.002), 7);
    assert.equal(linearChannelToSrgbByte(0.5), 188);
  });
});

describe("linearRgbToHex", () => {
  // Converts linear RGB triples to lowercase hex strings and returns a fallback for invalid input.
  it("converts linear RGB arrays and handles invalid input", () => {
    assert.equal(linearRgbToHex([0, 0, 0]), "#000000");
    assert.equal(linearRgbToHex([1, 1, 1]), "#ffffff");
    assert.equal(linearRgbToHex([1, 0, 0]), "#ff0000");
    assert.equal(linearRgbToHex(null), "#dce4ec");
    assert.equal(linearRgbToHex([0.5]), "#dce4ec");
  });
});

describe("linearLuminance", () => {
  // Computes Rec.709 relative luminance and falls back to 0.5 for invalid arrays.
  it("computes Rec709 luminance and falls back for invalid input", () => {
    assert.equal(linearLuminance([0, 0, 0]), 0);
    assert.ok(Math.abs(linearLuminance([1, 1, 1]) - 1) < 1e-12);
    assert.ok(Math.abs(linearLuminance([0, 1, 0]) - 0.7152) < 1e-12);
    assert.equal(linearLuminance(null), 0.5);
  });
});

describe("fresnelF0", () => {
  // Computes dielectric normal reflectance and falls back to 0.04 for non-positive or NaN IOR.
  it("computes Fresnel reflectance at normal incidence", () => {
    assert.ok(Math.abs(fresnelF0(1.5) - 0.04) < 1e-12);
    assert.equal(fresnelF0(1.0), 0);
    assert.ok(Math.abs(fresnelF0(1.333) - 0.02037) < 1e-4);
    assert.equal(fresnelF0(0), 0.04);
    assert.equal(fresnelF0(NaN), 0.04);
  });
});

describe("thermalDiffusivityMm2PerS", () => {
  // Computes thermal diffusivity in mm squared per second and returns zero for non-positive inputs.
  it("computes thermal diffusivity and guards non-positive denominators", () => {
    const oak = thermalDiffusivityMm2PerS(0.17, 700, 1760);
    assert.ok(Math.abs(oak - 0.137987) < 1e-4);
    assert.equal(thermalDiffusivityMm2PerS(1, 0, 1000), 0);
    assert.equal(thermalDiffusivityMm2PerS(1, 700, -1), 0);
  });
});

describe("meanAbsorption", () => {
  // Averages octave absorption arrays and returns null for missing or empty arrays.
  it("averages octave bands and returns null when empty", () => {
    assert.ok(Math.abs(meanAbsorption([0.1, 0.2, 0.3, 0.4, 0.5, 0.6]) - 0.35) < 1e-12);
    assert.equal(meanAbsorption([]), null);
    assert.equal(meanAbsorption(null), null);
  });
});

describe("transmissionLossDb", () => {
  // Computes 500 Hz mass-law transmission loss, clamping at zero and returning null for non-positive inputs.
  it("computes mass-law transmission loss and handles invalid inputs", () => {
    const tl = transmissionLossDb(2300, 0.1, 500);
    assert.ok(tl > 50 && tl < 60);
    assert.equal(transmissionLossDb(1, 0.001, 500), 0);
    assert.equal(transmissionLossDb(0, 0.1, 500), null);
    assert.equal(transmissionLossDb(2300, null, 500), null);
  });
});

describe("slipStoppingDistanceM", () => {
  // Computes kinematic stopping distance and returns null when friction is non-positive.
  it("computes stopping distance from friction and speed", () => {
    const d = slipStoppingDistanceM(0.5, 1.4, 9.81);
    assert.ok(Math.abs(d - (1.96 / 9.81)) < 1e-12);
    assert.equal(slipStoppingDistanceM(0), null);
    assert.equal(slipStoppingDistanceM(null), null);
  });
});

describe("materialCategory", () => {
  // Classifies materials into fluid, metal, wood, cloth, and stone filter buckets.
  it("classifies materials into UI filter categories", () => {
    assert.equal(materialCategory({ id: "air", phase: "gas", metal: false }), "fluid");
    assert.equal(materialCategory({ id: "water", phase: "liquid", metal: false }), "fluid");
    assert.equal(materialCategory({ id: "window-glass", phase: "solid", metal: false }), "fluid");
    assert.equal(materialCategory({ id: "copper", phase: "solid", metal: true }), "metal");
    assert.equal(materialCategory({ id: "oak", phase: "solid", metal: false }), "wood");
    assert.equal(materialCategory({ id: "wool-carpet", phase: "solid", metal: false }), "cloth");
    assert.equal(materialCategory({ id: "marble", phase: "solid", metal: false }), "stone");
  });
});

describe("uniqueSourceKeys", () => {
  // Deduplicates source keys, omits id and nulls, and sorts estimate last.
  it("deduplicates and sorts source keys with estimate last", () => {
    assert.deepEqual(
      uniqueSourceKeys({ id: "oak", albedo: "estimate", density: "et-density", heat: "crc", ior: null, friction: "et-density" }),
      ["crc", "et-density", "estimate"],
    );
    assert.deepEqual(uniqueSourceKeys(null), []);
  });
});
