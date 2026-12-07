import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { PRESETS, hashFromState, presetOf, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the page's opening view: the room preset at night,
  // bloom on, float targets assumed.
  it("defaults to the room at night", () => {
    assert.deepEqual(stateFromHash(""), {
      aperture: 2, shutter: 30, iso: 800, daylight: false, bloom: true, noFloat: false,
    });
  });

  // Every key is read: the dials, daylight, no bloom and the simulated
  // missing-float browser.
  it("reads every key of a full hash", () => {
    assert.deepEqual(stateFromHash("#f=8&t=250&iso=100&day&nobloom&nofloat"), {
      aperture: 8, shutter: 250, iso: 100, daylight: true, bloom: false, noFloat: true,
    });
  });

  // A dial value the page does not offer falls back to the default
  // instead of feeding an arbitrary number to the camera.
  it("ignores dial values the page does not offer", () => {
    const s = stateFromHash("#f=3&t=abc&iso=-5");
    assert.equal(s.aperture, 2);
    assert.equal(s.shutter, 30);
    assert.equal(s.iso, 800);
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
    const hash = "#f=8&t=250&iso=100&day&nobloom&nofloat";
    assert.equal(hashFromState(stateFromHash(hash)), hash);
  });

  // A partial state is filled from the defaults before writing.
  it("fills a partial state from the defaults", () => {
    assert.equal(hashFromState({ daylight: true }), "#day");
  });
});

describe("presetOf", () => {
  // The dials of each preset are recognised as that preset.
  it("recognises both presets", () => {
    assert.equal(presetOf({ ...PRESETS.room }), "room");
    assert.equal(presetOf({ ...PRESETS.window, daylight: true }), "window");
  });

  // Any other combination of dials is no preset.
  it("returns null for other dials", () => {
    assert.equal(presetOf({ aperture: 4, shutter: 30, iso: 800 }), null);
  });
});
