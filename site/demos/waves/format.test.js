import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hz, metres, shortMetres, percent, courant, ratio, cents, series } from "./format.js";

describe("hz", () => {
  // The guitar string's 110 Hz shows with one decimal, enough to see 0.5% errors.
  it("shows one decimal place", () => {
    assert.equal(hz(110), "110.0 Hz");
    assert.equal(hz(261.63), "261.6 Hz");
  });

  // Before anything is recorded the engine answers NaN, which shows as a dash.
  it("shows a dash for NaN or infinity", () => {
    assert.equal(hz(NaN), "–");
    assert.equal(hz(Infinity), "–");
  });
});

describe("metres", () => {
  // A fringe spacing of 0.18 m shows to the millimetre.
  it("shows millimetres", () => {
    assert.equal(metres(0.18), "0.180 m");
  });

  // No measured spacing yet shows as a dash.
  it("shows a dash for a missing distance", () => {
    assert.equal(metres(NaN), "–");
  });
});

describe("shortMetres", () => {
  // Slider settings like the pipe length show to the centimetre.
  it("shows centimetres", () => {
    assert.equal(shortMetres(0.6), "0.60 m");
    assert.equal(shortMetres(1.25), "1.25 m");
  });
});

describe("percent", () => {
  // The pluck point is a fraction of the string: 0.2 is 20% of the way along.
  it("rounds to a whole percent", () => {
    assert.equal(percent(0.2), "20%");
    assert.equal(percent(0.333), "33%");
  });

  // Nothing to show is a dash, not "NaN%".
  it("shows a dash for a missing percentage", () => {
    assert.equal(percent(NaN), "–");
  });
});

describe("courant", () => {
  // The time-step slider shows c·dt/h to two places, so 0.85 and 0.90 either
  // side of the 0.866 stability limit read differently.
  it("shows two decimal places", () => {
    assert.equal(courant(0.6), "0.60");
    assert.equal(courant(0.9), "0.90");
  });
});

describe("ratio", () => {
  // Overtone frequency ratios like the drum's 1.59334 and the box's 1.4733 show to three places.
  it("shows three decimal places", () => {
    assert.equal(ratio(1.59334), "1.593");
    assert.equal(ratio(1.4733), "1.473");
  });

  // Before enough periods have elapsed the engine answers NaN, which shows as a dash.
  it("shows a dash for missing or non-finite ratios", () => {
    assert.equal(ratio(NaN), "–");
    assert.equal(ratio(Infinity), "–");
  });
});

describe("cents", () => {
  // Piano partial stretch like +32.653 cents shows with a leading sign to one decimal place.
  it("formats signed pitch offsets in cents", () => {
    assert.equal(cents(32.653), "+32.7 cents");
    assert.equal(cents(-1.24), "-1.2 cents");
    assert.equal(cents(0), "0.0 cents");
    assert.equal(cents(-0.02), "0.0 cents");
  });

  // Missing or non-finite offsets (e.g. a pluck-point node) show as a dash.
  it("shows a dash for non-finite cents", () => {
    assert.equal(cents(NaN), "–");
    assert.equal(cents(Infinity), "–");
  });
});

describe("series", () => {
  // A stopped pipe's resonances run 1, 3, 5, 7 times its fundamental.
  it("rounds and joins the first few resonances", () => {
    assert.equal(series([140.06, 420.2, 700.3, 980.4]), "140, 420, 700, 980, … Hz");
  });

  // Bad values are skipped, and an empty series is a dash.
  it("skips non-numbers and shows a dash for nothing", () => {
    assert.equal(series([NaN, 220]), "220, … Hz");
    assert.equal(series([]), "–");
  });
});
