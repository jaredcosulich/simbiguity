import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { LUX_MAX, LUX_MIN, hashFromState, luxFromSlider, sliderFromLux, stateFromHash } from "./state.js";

const DEFAULT = { mode: "chart", lux: 0.5, lamp: true, vision: true, t: null, noFloat: false };

describe("stateFromHash", () => {
  // An empty hash is the default view: the chart at half a lux, seen by
  // an eye, the walk not held.
  it("reads an empty night hash as the defaults", () => {
    assert.deepEqual(stateFromHash(""), DEFAULT);
    assert.deepEqual(stateFromHash("#"), DEFAULT);
  });

  // Every setting the page can share is read back from its link.
  it("reads every night setting", () => {
    assert.deepEqual(stateFromHash("#mode=hall&lux=5&lamp=off&vision=off&t=30&nofloat"), {
      mode: "hall", lux: 5, lamp: false, vision: false, t: 30, noFloat: true,
    });
  });

  // A hand-edited link cannot push the dimmer outside its range or name a
  // mode that does not exist.
  it("clamps the lux and ignores unknown modes", () => {
    assert.equal(stateFromHash("#lux=9999").lux, LUX_MAX);
    assert.equal(stateFromHash("#lux=0.0001").lux, LUX_MIN);
    assert.equal(stateFromHash("#mode=attic").mode, "chart");
  });

  // Nonsense numbers fall back to the defaults instead of becoming NaN.
  it("falls back on nonsense numbers", () => {
    assert.equal(stateFromHash("#lux=abc").lux, 0.5);
    assert.equal(stateFromHash("#lux=-3").lux, 0.5);
    assert.equal(stateFromHash("#t=soon").t, null);
    assert.equal(stateFromHash("#t=-1").t, null);
  });
});

describe("hashFromState", () => {
  // The default view has the shortest link: none at all.
  it("leaves the defaults out of the night hash", () => {
    assert.equal(hashFromState(DEFAULT), "");
    assert.equal(hashFromState({}), "");
  });

  // Every non-default setting is written, and reads back the same.
  it("round-trips every night setting", () => {
    const s = { mode: "lamp", lux: 0.05, lamp: false, vision: false, t: 150, noFloat: true };
    const h = hashFromState(s);
    assert.equal(h, "#mode=lamp&lux=0.05&lamp=off&vision=off&t=150&nofloat");
    assert.deepEqual(stateFromHash(h), s);
  });
});

describe("sliderFromLux", () => {
  // The slider runs in powers of ten, so 0.01, 1 and 100 lux sit evenly
  // spaced at −2, 0 and 2.
  it("places lux on a log scale", () => {
    assert.equal(sliderFromLux(0.01), -2);
    assert.equal(sliderFromLux(1), 0);
    assert.equal(sliderFromLux(100), 2);
  });
});

describe("luxFromSlider", () => {
  // The inverse, rounded to two significant figures for a tidy readout
  // and link: 10^−0.3 ≈ 0.501 shows as 0.5.
  it("turns a slider position into tidy lux", () => {
    assert.equal(luxFromSlider(-0.3), 0.5);
    assert.equal(luxFromSlider("2"), 100);
    assert.equal(luxFromSlider(0), 1);
  });

  // The slider's ends cannot escape the dimmer's range.
  it("clamps to the dimmer range", () => {
    assert.equal(luxFromSlider(5), LUX_MAX);
    assert.equal(luxFromSlider(-5), LUX_MIN);
  });
});
