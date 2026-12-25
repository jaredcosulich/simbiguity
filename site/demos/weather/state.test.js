import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CHOICES, LABELS, SPEEDS, VIEWS, advanceHour, defaultAltitudeForView, hashFromState,
  mergeWeatherState, stateFromHash,
} from "./state.js";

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

  // Viewpoint, time-lapse speed and outdoor altitude survive a round trip too.
  it("round-trips view speed and altitude through the hash", () => {
    const s = { ...DEFAULT, view: "cloud", speed: "60", alt: 1650 };
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
    assert.equal(stateFromHash("#view=bogus&speed=999&alt=2").view, undefined);
    assert.equal(stateFromHash("#view=bogus&speed=999&alt=2").speed, undefined);
    assert.equal(stateFromHash("#view=bogus&speed=999&alt=2").alt, undefined);
  });
});

describe("defaultAltitudeForView", () => {
  // Ground viewpoints default to 5 m; inside-cloud view places the camera 35% into the cloud layer.
  it("picks 5 m outdoors and 35 percent into the layer for cloud view", () => {
    assert.equal(defaultAltitudeForView("room", { baseM: 1200, topM: 2800 }), 5);
    assert.equal(defaultAltitudeForView("sky", { baseM: 1200, topM: 2800 }), 5);
    assert.equal(defaultAltitudeForView("cloud", { baseM: 1200, topM: 2800 }), 1760);
    assert.equal(defaultAltitudeForView("cloud", null), 5);
  });
});

describe("mergeWeatherState", () => {
  // Switching viewpoints drops a stale manual altitude unless the patch supplies one.
  it("clears manual altitude on viewpoint change and keeps it otherwise", () => {
    const base = { ...DEFAULT, view: "sky", alt: 900 };
    assert.equal(mergeWeatherState(base, { hour: 14 }).alt, 900);
    assert.equal("alt" in mergeWeatherState(base, { view: "cloud" }), false);
    assert.equal(mergeWeatherState(base, { view: "cloud", alt: 1500 }).alt, 1500);
  });
});

describe("advanceHour", () => {
  // Time-lapse advances hours and wraps cleanly past midnight; paused or 1x leaves hour unchanged.
  it("advances and wraps hours only for time-lapse speeds above 1x", () => {
    assert.equal(advanceHour(12, 1, "0"), 12);
    assert.equal(advanceHour(12, 1, "1"), 12);
    assert.equal(advanceHour(12, 0, "60"), 12);
    assert.ok(Math.abs(advanceHour(12, 60, "60") - 13) < 1e-9);
    assert.ok(Math.abs(advanceHour(23.5, 60, "60") - 0.5) < 1e-9);
  });
});

describe("VIEWS and SPEEDS", () => {
  // Lists the three viewpoints and four time-lapse multipliers offered by the controls.
  it("exports the viewpoint and speed tables", () => {
    assert.deepEqual(VIEWS, ["room", "sky", "cloud"]);
    assert.deepEqual(SPEEDS, ["0", "1", "60", "300"]);
  });
});

describe("CHOICES", () => {
  // The page offers the five skies (including the afternoon shower) and the
  // sun demo's places, dates and window facings; the dates include the sun
  // demo's three moon nights, which a link can open though the page has
  // buttons only for the seasons.
  it("lists every choice the buttons offer", () => {
    assert.deepEqual(CHOICES.sky, ["seeded", "clear", "overcast", "storm", "shower"]);
    assert.equal(LABELS.sky.shower, "Shower after lunch");
    assert.deepEqual(stateFromHash("#sky=shower&hour=14"), { ...DEFAULT, sky: "shower", hour: 14 });
    assert.deepEqual([CHOICES.place.length, CHOICES.date.length, CHOICES.facing.length], [4, 7, 4]);
    assert.ok(CHOICES.date.includes("fullmoon"));
  });
});
