import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CHOICES, hashFromState, stateFromHash } from "./state.js";

const DEFAULT = {
  sky: "seeded", seed: 216, hour: 9, place: "london", date: "jun", facing: "w", t: null, noFloat: false,
};

describe("stateFromHash", () => {
  // An empty hash is the page's opening view: the seeded day 216 in London
  // on the June solstice at 9 am, the window facing west.
  it("defaults to the seeded June morning in London", () => {
    assert.deepEqual(stateFromHash(""), DEFAULT);
  });

  // Every key is read, so a shared link reopens exactly the same view.
  it("reads every weather key", () => {
    assert.deepEqual(stateFromHash("#sky=storm&seed=56&hour=21&place=sydney&date=dec&facing=s&t=3&nofloat"), {
      sky: "storm", seed: 56, hour: 21, place: "sydney", date: "dec", facing: "s", t: 3, noFloat: true,
    });
  });

  // Nonsense falls back to the default for that key only: an unknown sky,
  // a negative or fractional seed, an hour off the clock, a hold over 60 s.
  it("falls back per key on nonsense", () => {
    assert.deepEqual(stateFromHash("#sky=hail&seed=-1&hour=25&t=99&place=quito"), { ...DEFAULT, place: "quito" });
    assert.equal(stateFromHash("#seed=1.5").seed, 216);
    assert.equal(stateFromHash("#seed=4294967296").seed, 216);
  });
});

describe("hashFromState", () => {
  // The default view has an empty hash, so the plain page URL is canonical.
  it("leaves the weather defaults out", () => {
    assert.equal(hashFromState(DEFAULT), "");
  });

  // Any state survives a round trip through the hash.
  it("round-trips a weather view through the hash", () => {
    const s = { ...DEFAULT, sky: "overcast", hour: 15, facing: "e", t: 2.5, noFloat: true };
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});

describe("CHOICES", () => {
  // The page offers the four skies and the sun demo's places, dates and
  // window facings; the dates include the sun demo's three moon nights,
  // which a link can open though the page has buttons only for the seasons.
  it("lists every choice the buttons offer", () => {
    assert.deepEqual(CHOICES.sky, ["seeded", "clear", "overcast", "storm"]);
    assert.deepEqual([CHOICES.place.length, CHOICES.date.length, CHOICES.facing.length], [4, 7, 4]);
    assert.ok(CHOICES.date.includes("fullmoon"));
  });
});
