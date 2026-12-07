import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CHOICES, LABELS, clock, hashFromState, stateFromHash } from "./state.js";

const DEFAULT = { place: "london", date: "jun", hour: 17, haze: "clear", facing: "w", noFloat: false };

describe("stateFromHash", () => {
  // An empty hash is the page's opening view: London at 5 pm on the June
  // solstice, clear air, the window facing west into the evening sun.
  it("defaults to a June evening in London", () => {
    assert.deepEqual(stateFromHash(""), DEFAULT);
  });

  // Every key is read, so a shared link reopens exactly the same view.
  it("reads every key", () => {
    assert.deepEqual(stateFromHash("#place=tromso&date=dec&hour=9.5&haze=hazy&facing=s&nofloat"), {
      place: "tromso", date: "dec", hour: 9.5, haze: "hazy", facing: "s", noFloat: true,
    });
  });

  // The three moon nights of December 2025 are dates too, each with a
  // label saying which moon it shows.
  it("offers the moon nights", () => {
    for (const night of ["fullmoon", "newmoon", "crescent"]) {
      assert.equal(stateFromHash(`#date=${night}`).date, night);
    }
    assert.equal(LABELS.date.fullmoon, "4 Dec (full moon)");
    assert.equal(LABELS.date.newmoon, "19 Dec (no moon)");
  });

  // Choices the page does not offer and hours outside 0..24 (or not
  // numbers) fall back to the defaults instead of reaching the bridge.
  it("ignores values the page does not offer", () => {
    assert.deepEqual(stateFromHash("#place=paris&date=may&haze=foggy&facing=up"), DEFAULT);
    assert.equal(stateFromHash("#hour=24").hour, 17);
    assert.equal(stateFromHash("#hour=-1").hour, 17);
    assert.equal(stateFromHash("#hour=noon").hour, 17);
    assert.equal(stateFromHash("#hour=0").hour, 0);
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the opening view's link is the bare page.
  it("is empty for the default view", () => {
    assert.equal(hashFromState(DEFAULT), "");
  });

  // Any view survives a trip through its link unchanged.
  it("round-trips a sun view through its link", () => {
    const s = { place: "sydney", date: "mar", hour: 6.25, haze: "crisp", facing: "e", noFloat: true };
    assert.equal(hashFromState(s), "#place=sydney&date=mar&hour=6.25&haze=crisp&facing=e&nofloat");
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});

describe("clock", () => {
  // Fractional hours read as a 24-hour clock: 17.25 h is 17:15, and a
  // time just short of midnight rounds to the minute.
  it("formats hours as HH:MM", () => {
    assert.equal(clock(17.25), "17:15");
    assert.equal(clock(0), "00:00");
    assert.equal(clock(9.5), "09:30");
    assert.equal(clock(23.999), "00:00");
  });

  // Sunrise can fall before midnight UTC or after it; the clock wraps
  // into one day so -1 h reads 23:00 and 25 h reads 01:00. No number at
  // all (a sun that never rises) reads as a dash.
  it("wraps out-of-day hours and dashes NaN", () => {
    assert.equal(clock(-1), "23:00");
    assert.equal(clock(25), "01:00");
    assert.equal(clock(NaN), "—");
  });
});

describe("LABELS", () => {
  // Every choice the page offers has a label, so no button or readout
  // ever shows a raw key.
  it("labels every choice", () => {
    for (const [key, list] of Object.entries(CHOICES)) {
      for (const v of list) assert.ok(LABELS[key][v], `${key}=${v}`);
    }
  });
});
