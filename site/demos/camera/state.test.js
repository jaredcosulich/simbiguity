import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { gradingCode, PRESETS, hashFromState, presetOf, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the page's opening view: the room preset at night,
  // focus 3.1 m, autofocus off, neutral grading, bloom on, float targets assumed.
  it("defaults to the room at night", () => {
    assert.deepEqual(stateFromHash(""), {
      aperture: 2, shutter: 30, iso: 800, focus: 3.1, autofocus: false,
      grading: "neutral", daylight: false, bloom: true, noFloat: false,
    });
  });

  // Every key is read: the dials, focus, autofocus, grading LUT, daylight, no bloom and nofloat.
  it("reads every key of a full hash", () => {
    assert.deepEqual(stateFromHash("#f=8&t=250&iso=100&focus=1.65&af&grade=daylight&day&nobloom&nofloat"), {
      aperture: 8, shutter: 250, iso: 100, focus: 1.65, autofocus: true,
      grading: "daylight", daylight: true, bloom: false, noFloat: true,
    });
  });

  // A dial, focus or grading value the page does not offer falls back or clamps safely.
  it("ignores dial values the page does not offer", () => {
    const s = stateFromHash("#f=3&t=abc&iso=-5&focus=99&grade=unknown");
    assert.equal(s.aperture, 2);
    assert.equal(s.shutter, 30);
    assert.equal(s.iso, 800);
    assert.equal(s.focus, 8);
    assert.equal(s.grading, "neutral");
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the opening view's link is the bare page.
  it("writes nothing for the defaults", () => {
    assert.equal(hashFromState(stateFromHash("")), "");
  });

  // Writing a state and reading it back gives the same state: every view
  // is a shareable link.
  it("round trips through the hash", () => {
    const hash = "#f=8&t=250&iso=100&focus=1.65&af&grade=overcast&day&nobloom&nofloat";
    assert.equal(hashFromState(stateFromHash(hash)), hash);
  });

  // A partial state is filled from the defaults before writing.
  it("fills a partial state from the defaults", () => {
    assert.equal(hashFromState({ daylight: true }), "#day");
  });
});

describe("gradingCode", () => {
  // Maps neutral, daylight, and overcast presets to their WASM numeric codes, defaulting to 0.
  it("maps grading names to numeric LUT codes", () => {
    assert.equal(gradingCode("neutral"), 0);
    assert.equal(gradingCode("daylight"), 1);
    assert.equal(gradingCode("overcast"), 2);
    assert.equal(gradingCode("invalid"), 0);
  });
});

describe("presetOf", () => {
  // The dials and focus/daylight of each preset are recognised as that preset.
  it("recognises exposure and footage presets", () => {
    assert.equal(presetOf({ ...PRESETS.room }), "room");
    assert.equal(presetOf({ ...PRESETS.window, daylight: true }), "window");
    assert.equal(presetOf({ ...PRESETS.portrait }), "portrait");
    assert.equal(presetOf({ ...PRESETS.freeze }), "freeze");
    assert.equal(presetOf({ ...PRESETS.smear }), "smear");
    assert.equal(presetOf({ ...PRESETS.grain }), "grain");
  });

  // Any other combination of dials is no preset.
  it("returns null for other dials", () => {
    assert.equal(presetOf({ aperture: 4, shutter: 30, iso: 800, daylight: true }), null);
  });
});
