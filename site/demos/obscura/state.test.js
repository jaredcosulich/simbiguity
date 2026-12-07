import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  HOLE_MAX_MM, HOLE_MIN_MM, SCREEN_MAX_M, SCREEN_MIN_M,
  hashFromState, holeFromSlider, screenFromSlider, sliderFromHole, stateFromHash,
} from "./state.js";

const DEFAULT = { holeMm: 2.44, screenM: 3, sky: "sunny", adjusted: false, noFloat: false };

describe("stateFromHash", () => {
  // An empty hash is the default room: Rayleigh's best hole for a screen
  // 3 m away, a sunny garden, eyes that have just walked in.
  it("reads an empty obscura hash as the defaults", () => {
    assert.deepEqual(stateFromHash(""), DEFAULT);
    assert.deepEqual(stateFromHash("#"), DEFAULT);
  });

  // Every setting the page can share is read back from its link.
  it("reads every obscura setting", () => {
    assert.deepEqual(stateFromHash("#hole=10&screen=2&sky=dusk&eyes=adjusted&nofloat"), {
      holeMm: 10, screenM: 2, sky: "dusk", adjusted: true, noFloat: true,
    });
  });

  // A hand-edited link cannot drill a hole or slide the screen outside
  // the sliders' ranges, or name a sky that does not exist.
  it("clamps the hole and screen and ignores unknown skies", () => {
    assert.equal(stateFromHash("#hole=500").holeMm, HOLE_MAX_MM);
    assert.equal(stateFromHash("#hole=0.01").holeMm, HOLE_MIN_MM);
    assert.equal(stateFromHash("#screen=40").screenM, SCREEN_MAX_M);
    assert.equal(stateFromHash("#screen=0").screenM, SCREEN_MIN_M);
    assert.equal(stateFromHash("#sky=fog").sky, "sunny");
  });

  // Nonsense numbers fall back to the defaults instead of becoming NaN; a
  // hole of zero or less is no hole at all.
  it("falls back on nonsense obscura numbers", () => {
    assert.equal(stateFromHash("#hole=abc").holeMm, 2.44);
    assert.equal(stateFromHash("#hole=-3").holeMm, 2.44);
    assert.equal(stateFromHash("#hole=0").holeMm, 2.44);
    assert.equal(stateFromHash("#screen=far").screenM, 3);
    assert.equal(stateFromHash("#eyes=closed").adjusted, false);
  });
});

describe("hashFromState", () => {
  // The default room has an empty hash, so the plain page link is the
  // default view.
  it("leaves the obscura defaults out", () => {
    assert.equal(hashFromState(DEFAULT), "");
    assert.equal(hashFromState({}), "");
  });

  // A changed setting is written, and reading the hash back gives the
  // same state: links round-trip.
  it("round-trips every obscura setting", () => {
    const s = { holeMm: 20, screenM: 1.5, sky: "moonlight", adjusted: true, noFloat: true };
    assert.equal(hashFromState(s), "#hole=20&screen=1.5&sky=moonlight&eyes=adjusted&nofloat");
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});

describe("holeFromSlider", () => {
  // The hole slider is logarithmic: position 0 is 1 mm, 1 is 10 mm and
  // log₁₀ 2.44 ≈ 0.39 is the default 2.4 mm hole, to two figures.
  it("reads the logarithmic hole slider", () => {
    assert.equal(holeFromSlider(0), 1);
    assert.equal(holeFromSlider("1"), 10);
    assert.equal(holeFromSlider(0.39), 2.5);
  });

  // The slider's ends are clamped to the holes the room allows.
  it("clamps the hole slider to its range", () => {
    assert.equal(holeFromSlider(-3), HOLE_MIN_MM);
    assert.equal(holeFromSlider(3), HOLE_MAX_MM);
  });

  // Placing the slider for a hole and reading it back gives the hole.
  it("inverts sliderFromHole", () => {
    for (const mm of [0.2, 1, 2.4, 10, 50]) assert.equal(holeFromSlider(sliderFromHole(mm)), mm);
  });
});

describe("screenFromSlider", () => {
  // The screen slides in 5 cm steps between 1 m and 4 m.
  it("rounds the screen to 5 cm and clamps it", () => {
    assert.equal(screenFromSlider("2.53"), 2.55);
    assert.equal(screenFromSlider(2.51), 2.5);
    assert.equal(screenFromSlider(0.2), SCREEN_MIN_M);
    assert.equal(screenFromSlider(9), SCREEN_MAX_M);
  });
});
