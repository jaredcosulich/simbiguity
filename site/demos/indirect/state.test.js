import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  EFFECTS,
  appendLampXToHash,
  governorReplayFromHash,
  hashFromState,
  lampXFromHash,
  renderScaleFromHash,
  stateFromHash,
} from "./state.js";

const ALL_ON = { probes: true, ao: true, reflections: true };

describe("EFFECTS", () => {
  // The page lists the effects in this order: probes, then ambient
  // occlusion, then reflections.
  it("lists the three effects in page order", () => {
    assert.deepEqual(EFFECTS, ["probes", "ao", "reflections"]);
  });
});

describe("stateFromHash", () => {
  // An empty hash is the default view: the foyer with the chandelier on,
  // time running live, every effect on and float targets used.
  it("reads an empty hash as the lit foyer with every effect on", () => {
    assert.deepEqual(stateFromHash(""), { shot: "foyer", light: true, t: null, effects: ALL_ON, noFloat: false });
  });

  // Every setting can be named in the hash, so any view is a link.
  it("reads every setting from the hash", () => {
    assert.deepEqual(stateFromHash("#shot=floor&light=off&t=0.25&probes=off&ao=off&reflections=off&nofloat"), {
      shot: "floor",
      light: false,
      t: 0.25,
      effects: { probes: false, ao: false, reflections: false },
      noFloat: true,
    });
  });

  // Each effect is switched off on its own; the others stay on.
  it("switches off only the effects the hash names", () => {
    assert.deepEqual(stateFromHash("#ao=off").effects, { probes: true, ao: false, reflections: true });
  });

  // A shot that does not exist falls back to the foyer instead of
  // breaking the page.
  it("ignores an unknown shot", () => {
    assert.equal(stateFromHash("#shot=attic").shot, "foyer");
  });

  // A time that is negative, not a number, infinite or empty means live
  // time, not a held picture.
  it("ignores bad held times", () => {
    for (const t of ["-1", "soon", "Infinity", ""]) assert.equal(stateFromHash(`#t=${t}`).t, null, t);
  });

  // Time zero is a real held time, the instant of the switch, not the
  // same as no time at all.
  it("keeps a held time of zero", () => {
    assert.equal(stateFromHash("#t=0").t, 0);
  });

  // nofloat is a bare flag: its presence alone turns float targets off.
  it("reads nofloat as a bare flag", () => {
    assert.equal(stateFromHash("#nofloat").noFloat, true);
    assert.equal(stateFromHash("nofloat").noFloat, true);
  });
});

describe("hashFromState", () => {
  // The default view has an empty hash, so the plain page URL stays clean.
  it("writes the default view as an empty hash", () => {
    assert.equal(hashFromState({ shot: "foyer", light: true, t: null, effects: ALL_ON, noFloat: false }), "");
    assert.equal(hashFromState({}), "");
  });

  // Only what differs from the default is written, in a fixed order.
  it("writes only the settings that differ from the default", () => {
    assert.equal(
      hashFromState({ shot: "floor", light: false, t: 0.5, effects: { probes: false, reflections: false }, noFloat: true }),
      "#shot=floor&light=off&t=0.5&probes=off&reflections=off&nofloat",
    );
    assert.equal(hashFromState({ effects: { ao: false } }), "#ao=off");
  });

  // Reading back a written hash gives the same state, so a shared link
  // opens exactly the view it was copied from.
  it("round-trips every state through the hash", () => {
    const states = [
      { shot: "foyer", light: true, t: null, effects: ALL_ON, noFloat: false },
      { shot: "floor", light: false, t: 0, effects: { probes: false, ao: true, reflections: false }, noFloat: true },
      { shot: "floor", light: true, t: 1.75, effects: { probes: true, ao: false, reflections: true }, noFloat: false },
      { shot: "sofa", light: true, t: null, effects: ALL_ON, noFloat: false },
    ];
    for (const s of states) assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});

describe("lampXFromHash and appendLampXToHash", () => {
  // Verifies lampXFromHash reads and clamps offsets from hash or search and defaults to zero.
  it("parses and clamps lampX offsets from hash and query string", () => {
    assert.equal(lampXFromHash("", ""), 0);
    assert.equal(lampXFromHash("#shot=sofa&lampX=1.25", ""), 1.25);
    assert.equal(lampXFromHash("", "?lampX=-0.75"), -0.75);
    assert.equal(lampXFromHash("#lampX=5.0", ""), 1.5);
    assert.equal(lampXFromHash("#lampX=-5.0", ""), -1.5);
    assert.equal(lampXFromHash("#lampX=nope", ""), 0);
  });

  // Verifies appendLampXToHash omits near-zero offsets and formats non-zero offsets cleanly.
  it("appends formatted non-zero lampX onto empty or existing hashes", () => {
    assert.equal(appendLampXToHash("#shot=sofa", 0), "#shot=sofa");
    assert.equal(appendLampXToHash("#shot=sofa", 0.0001), "#shot=sofa");
    assert.equal(appendLampXToHash("#shot=sofa", 1.35), "#shot=sofa&lampX=1.35");
    assert.equal(appendLampXToHash("", -0.5), "#lampX=-0.50");
  });
});

describe("renderScaleFromHash", () => {
  // Parses and clamps optional render scale overrides from hash or query string and treats auto as unset.
  it("parses clamps and ignores auto or invalid render scale overrides", () => {
    assert.equal(renderScaleFromHash("", ""), null);
    assert.equal(renderScaleFromHash("#scale=auto", ""), null);
    assert.equal(renderScaleFromHash("#scale=nope", ""), null);
    assert.equal(renderScaleFromHash("#scale=0.8", ""), 0.8);
    assert.equal(renderScaleFromHash("", "?scale=0.75"), 0.75);
    assert.equal(renderScaleFromHash("#scale=0.9", "?scale=0.6"), 0.9);
    assert.equal(renderScaleFromHash("#scale=0.1", ""), 0.5);
    assert.equal(renderScaleFromHash("#scale=2.0", ""), 1.0);
  });
});

describe("governorReplayFromHash", () => {
  // Parses optional govWalk, govCalm, and govStill replay pairs and clamps frame times and counts.
  it("parses walk calm and still governor replay sequences", () => {
    assert.equal(governorReplayFromHash("", ""), null);
    assert.equal(governorReplayFromHash("#govWalk=bad", ""), null);
    assert.deepEqual(governorReplayFromHash("#govWalk=40,30&govStill=10,45", ""), {
      walk: { ms: 40, frames: 30 },
      still: { ms: 10, frames: 45 },
    });
    assert.deepEqual(
      governorReplayFromHash("#govWalk=999,200&govCalm=12,15&govStill=0.1,10", ""),
      {
        walk: { ms: 500, frames: 120 },
        calm: { ms: 12, frames: 15 },
        still: { ms: 1, frames: 10 },
      },
    );
    assert.equal(governorReplayFromHash("#govWalk=30,0", ""), null);
  });
});
