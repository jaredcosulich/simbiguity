import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULTS, VIEWS, stateFromHash, hashFromState } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash opens the plucked string with every default.
  it("gives the defaults for an empty hash", () => {
    assert.deepEqual(stateFromHash(""), { ...DEFAULTS });
  });

  // A link can choose a view and settings directly.
  it("reads every setting", () => {
    assert.deepEqual(
      stateFromHash("#view=pipe&string=piano&pluck=0.3&pipe=closed&length=0.9&tank=drum&strike=centre&d=0.12&courant=0.95"),
      {
        view: "pipe",
        string: "piano",
        pluck: 0.3,
        pipe: "closed",
        pipeLength: 0.9,
        tank: "drum",
        strike: "centre",
        d: 0.12,
        courant: 0.95,
      },
    );
  });

  // Selecting the piano preset without an explicit pluck defaults to 14% to avoid the 10th-partial node.
  it("defaults piano pluck to fourteen percent and rejects unknown string presets", () => {
    const piano = stateFromHash("#string=piano");
    assert.equal(piano.view, "string");
    assert.equal(piano.string, "piano");
    assert.equal(piano.pluck, 0.14);

    const unknown = stateFromHash("#string=harpsichord");
    assert.equal(unknown.string, "guitar");
    assert.equal(unknown.pluck, DEFAULTS.pluck);
  });

  // Without a view, a link that sets a tank setting opens the tank, and one
  // that sets a pipe setting opens the pipes.
  it("infers the view from the settings in the link", () => {
    assert.equal(stateFromHash("#d=0.1").view, "tank");
    assert.equal(stateFromHash("#courant=1").view, "tank");
    assert.equal(stateFromHash("#tank=drum").view, "tank");
    assert.equal(stateFromHash("#tank=rect").tank, "rect");
    assert.equal(stateFromHash("#strike=centre").view, "tank");
    assert.equal(stateFromHash("#strike=centre").strike, "centre");
    assert.equal(stateFromHash("#pipe=closed").view, "pipe");
    assert.equal(stateFromHash("#length=1").view, "pipe");
  });

  // Out-of-range numbers are clamped to the slider's range; nonsense falls
  // back to the default.
  it("clamps out-of-range values and ignores nonsense", () => {
    const s = stateFromHash("#pluck=9&length=0.01&d=abc&courant=-3");
    assert.equal(s.pluck, 0.5);
    assert.equal(s.pipeLength, 0.2);
    assert.equal(s.d, DEFAULTS.d);
    assert.equal(s.courant, 0.1);
  });

  // An unknown view name is ignored; unknown pipe, tank, and strike fall back to defaults.
  it("ignores an unknown view and pipe type", () => {
    const s = stateFromHash("#view=ocean&pipe=bent&tank=bell&strike=rim");
    assert.equal(s.view, "tank");
    assert.equal(s.pipe, "open");
    assert.equal(s.tank, "slits");
    assert.equal(s.strike, "off-centre");
    assert.ok(VIEWS.includes(s.view));
  });
});

describe("hashFromState", () => {
  // The default state needs no hash at all, so the plain URL stays clean.
  it("is empty for the defaults", () => {
    assert.equal(hashFromState({ ...DEFAULTS }), "");
  });

  // Only settings that differ from the defaults are written.
  it("writes only what changed", () => {
    assert.equal(hashFromState({ ...DEFAULTS, view: "tank", courant: 1 }), "#view=tank&courant=1");
  });

  // Writing a state and reading it back gives the same state, so every view
  // of the demo can be shared as a link.
  it("round-trips a waves link through stateFromHash", () => {
    const s = {
      view: "pipe",
      string: "piano",
      pluck: 0.35,
      pipe: "closed",
      pipeLength: 1.2,
      tank: "drum",
      strike: "centre",
      d: 0.3,
      courant: 0.7,
    };
    assert.deepEqual(stateFromHash(hashFromState(s)), s);

    // Piano preset with its 0.14 default pluck omits pluck; explicit 0.2 round-trips intact.
    const pianoDefault = { ...DEFAULTS, string: "piano", pluck: 0.14 };
    assert.equal(hashFromState(pianoDefault), "#string=piano");
    assert.deepEqual(stateFromHash(hashFromState(pianoDefault)), pianoDefault);

    const pianoAtTwenty = { ...DEFAULTS, string: "piano", pluck: 0.2 };
    assert.equal(hashFromState(pianoAtTwenty), "#string=piano&pluck=0.2");
    assert.deepEqual(stateFromHash(hashFromState(pianoAtTwenty)), pianoAtTwenty);
  });
});
