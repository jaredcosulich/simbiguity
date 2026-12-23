import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CHOICES, DEFAULTS, clampHour, clampRain, clampTurbidity, hashFromState, poseFromHash, stateFromHash } from "./state.js";

describe("clampHour", () => {
  // Keeps valid daytime solar hours unchanged.
  it("preserves valid solar hours", () => {
    assert.equal(clampHour(6.3), 6.3);
    assert.equal(clampHour(12.0), 12.0);
    assert.equal(clampHour(17.75), 17.75);
  });

  // Clamps out-of-range solar hours to the slider bounds of 5.5 through 20.0.
  it("clamps hours outside slider bounds", () => {
    assert.equal(clampHour(0), 5.5);
    assert.equal(clampHour(-4), 5.5);
    assert.equal(clampHour(23.5), 20.0);
  });

  // Falls back to the default noon hour when given non-finite input.
  it("falls back to default hour on non-finite values", () => {
    assert.equal(clampHour(NaN), DEFAULTS.hour);
    assert.equal(clampHour(Infinity), DEFAULTS.hour);
    assert.equal(clampHour(-Infinity), DEFAULTS.hour);
  });
});

describe("clampTurbidity", () => {
  // Keeps atmospheric turbidity within the physical alpine-to-hazy range.
  it("preserves valid turbidity values", () => {
    assert.equal(clampTurbidity(1.7), 1.7);
    assert.equal(clampTurbidity(3.5), 3.5);
    assert.equal(clampTurbidity(8.0), 8.0);
  });

  // Clamps turbidity below clear alpine air or above heavy haze.
  it("clamps turbidity outside physical bounds", () => {
    assert.equal(clampTurbidity(0.5), 1.7);
    assert.equal(clampTurbidity(15.0), 8.0);
  });

  // Falls back to default turbidity on NaN or infinite inputs.
  it("falls back to default turbidity on non-finite values", () => {
    assert.equal(clampTurbidity(NaN), DEFAULTS.turbidity);
    assert.equal(clampTurbidity(Infinity), DEFAULTS.turbidity);
  });
});

describe("clampRain", () => {
  // Keeps rain soil wetness within the normalized 0 to 1 range.
  it("preserves valid rain wetness values", () => {
    assert.equal(clampRain(0.0), 0.0);
    assert.equal(clampRain(0.55), 0.55);
    assert.equal(clampRain(0.95), 0.95);
    assert.equal(clampRain(1.0), 1.0);
  });

  // Clamps out-of-range rain wetness to 0 and 1 and falls back on non-finite values.
  it("clamps out-of-range rain values and handles non-finite inputs", () => {
    assert.equal(clampRain(-0.4), 0.0);
    assert.equal(clampRain(2.5), 1.0);
    assert.equal(clampRain(NaN), DEFAULTS.rain);
    assert.equal(clampRain(Infinity), DEFAULTS.rain);
  });
});

describe("stateFromHash", () => {
  // An empty or missing hash opens on the default hilltop noon view.
  it("reads an empty hash as default landscape state", () => {
    assert.deepEqual(stateFromHash(""), DEFAULTS);
    assert.deepEqual(stateFromHash("#"), DEFAULTS);
    assert.deepEqual(stateFromHash(null), DEFAULTS);
  });

  // Reads every supported URL hash parameter including rain, rings, nofloat and air flags.
  it("reads every setting from the hash", () => {
    assert.deepEqual(stateFromHash("#hour=17.75&turbidity=4.2&rain=0.95&view=wet-valley&world=empty&rings=1&nofloat=1&air=0"), {
      hour: 17.75,
      turbidity: 4.2,
      rain: 0.95,
      view: "wet-valley",
      world: "empty",
      rings: true,
      noFloat: true,
      air: false,
    });
  });

  // Accepts every camera preset view including path, cliff, wet-valley and fly-2km.
  it("accepts all six camera view modes", () => {
    for (const v of ["walk", "fly", "path", "cliff", "wet-valley", "fly-2km"]) {
      assert.equal(stateFromHash(`#view=${v}`).view, v);
    }
  });

  // Ignores unknown view or world choices and clamps bad numeric values.
  it("ignores unknown choices and clamps bad numbers", () => {
    const s = stateFromHash("#hour=99&turbidity=-2&view=orbit&world=mars&rings=0");
    assert.equal(s.hour, 20.0);
    assert.equal(s.turbidity, 1.7);
    assert.equal(s.view, "walk");
    assert.equal(s.world, "hills");
    assert.equal(s.rings, false);
    assert.ok(CHOICES.view.includes(s.view));
    assert.ok(CHOICES.world.includes(s.world));
  });

  // Accepts truthy aliases for rings and nofloat flags.
  it("parses true and on aliases for boolean flags", () => {
    assert.equal(stateFromHash("#rings=true").rings, true);
    assert.equal(stateFromHash("#rings=on").rings, true);
    assert.equal(stateFromHash("#nofloat=true").noFloat, true);
  });
});

describe("hashFromState", () => {
  // Default state serializes to an empty hash so the base URL stays clean.
  it("omits default values from the hash", () => {
    assert.equal(hashFromState(DEFAULTS), "");
  });

  // Non-default settings round-trip cleanly through hashFromState and stateFromHash.
  it("round-trips non-default landscape settings", () => {
    const s = { hour: 17.75, turbidity: 4.5, rain: 0.95, view: "cliff", world: "empty", rings: true, noFloat: true, air: false };
    const hash = hashFromState(s);
    assert.equal(hash, "#hour=17.75&turbidity=4.5&rain=0.95&view=cliff&world=empty&rings=1&nofloat=1&air=0");
    assert.deepEqual(stateFromHash(hash), s);
  });
});

describe("poseFromHash", () => {
  // Parses close and far range presets and explicit coordinate poses from the URL hash.
  it("parses close far and explicit at poses and returns null otherwise", () => {
    assert.equal(poseFromHash(""), null);
    assert.equal(poseFromHash("#hour=12"), null);
    assert.deepEqual(poseFromHash("#range=close"), { x: -0.2, z: -3.2, yaw: 6, pitch: -11 });
    assert.deepEqual(poseFromHash("#range=far"), { x: 0.0, z: 18.0, yaw: 0, pitch: -4 });
    assert.deepEqual(poseFromHash("#at=3.5,-10,25,-8"), { x: 3.5, z: -10, yaw: 25, pitch: -8 });
    assert.deepEqual(poseFromHash("#at=1,2"), { x: 1, z: 2, yaw: 0, pitch: -6 });
    assert.equal(poseFromHash("#at=bad,2"), null);
  });
});
