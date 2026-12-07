import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULT_STATE, LIGHTS, SCENES, hashFromState, kelvinOf, polyline, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default view: the two greens under the 2200 K lamp
  // (dial stop 1), with the fading slider at half way.
  it("reads an empty hash as the default view", () => {
    assert.deepEqual(stateFromHash(""), { scene: "metamerism", light: 1, fade: 50 });
    assert.deepEqual(stateFromHash(undefined), DEFAULT_STATE);
  });

  // Every setting can be named in the hash, so any view is a link.
  it("reads every setting from the hash", () => {
    assert.deepEqual(stateFromHash("#scene=fading&light=4&fade=30"), { scene: "fading", light: 4, fade: 30 });
  });

  // A scene that does not exist falls back to the default scene rather than
  // showing an empty stage.
  it("ignores an unknown scene", () => {
    assert.equal(stateFromHash("#scene=rainbow").scene, "metamerism");
  });

  // Numbers out of range are clamped to the nearest dial stop or per cent,
  // fractions rounded, and non-numbers fall back to the default.
  it("clamps and rounds numbers and drops nonsense", () => {
    assert.equal(stateFromHash("#light=99").light, LIGHTS.length - 1);
    assert.equal(stateFromHash("#light=-3").light, 0);
    assert.equal(stateFromHash("#fade=140").fade, 100);
    assert.equal(stateFromHash("#fade=12.6").fade, 13);
    assert.equal(stateFromHash("#fade=lots").fade, 50);
  });
});

describe("hashFromState", () => {
  // The default view has no hash at all, so the plain address stays clean.
  it("writes nothing for the default view", () => {
    assert.equal(hashFromState(DEFAULT_STATE), "");
  });

  // Only settings that differ from the default are written, and reading the
  // hash back gives the same state.
  it("writes only what changed and round-trips", () => {
    const s = { scene: "palette", light: 4, fade: 50 };
    assert.equal(hashFromState(s), "#scene=palette&light=4");
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
    for (const scene of SCENES) assert.deepEqual(stateFromHash(hashFromState({ ...s, scene })).scene, scene);
  });
});

describe("kelvinOf", () => {
  // The dial runs from a 1900 K candle to daylight; daylight is sent to the
  // bridge as 0, which Rust reads as CIE D65.
  it("maps dial stops to kelvin", () => {
    assert.equal(kelvinOf(0), 1900);
    assert.equal(kelvinOf(2), 2856);
    assert.equal(kelvinOf(4), 0);
  });

  // A stop off either end of the dial is pulled back onto it.
  it("clamps stops off the dial", () => {
    assert.equal(kelvinOf(-1), 1900);
    assert.equal(kelvinOf(9), 0);
  });
});

describe("polyline", () => {
  // Three values across a 400 × 100 box: x spreads evenly from 0 to 400,
  // and y is flipped so 1 (full reflectance) is the top edge.
  it("spreads points across the box with y up", () => {
    assert.equal(polyline([0, 0.5, 1], 400, 100), "0.0,100.0 200.0,50.0 400.0,0.0");
  });

  // With `top` = 0.5 the scale is stretched: 0.5 reaches the top edge.
  it("stretches the scale to top", () => {
    assert.equal(polyline([0.25, 0.5], 10, 10, 0.5), "0.0,5.0 10.0,0.0");
  });
});
