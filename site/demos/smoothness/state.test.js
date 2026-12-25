import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  SCALE_PRESETS,
  hashFromState,
  hashWithScale,
  scaleFromHash,
  stateFromHash,
  timeFromHash,
  toggled,
} from "./state.js";

const DEFAULTS = { taa: true, interpolate: true, drift: true, heavy: false, paused: false };

describe("stateFromHash", () => {
  // An empty or missing hash is the page's opening view: everything that
  // makes motion smooth is on, nothing heavy has happened, time runs.
  it("defaults to smooth and running", () => {
    assert.deepEqual(stateFromHash(""), DEFAULTS);
    assert.deepEqual(stateFromHash(undefined), DEFAULTS);
  });

  // Every key is read: the capture-friendly still view the scenarios use
  // turns drift off and pauses.
  it("reads every key of a full hash", () => {
    assert.deepEqual(stateFromHash("#taa=0&interp=0&drift=0&heavy=1&paused=1"), {
      taa: false, interpolate: false, drift: false, heavy: true, paused: true,
    });
  });

  // A bare key means on and only "0" means off, so `#paused` alone pauses.
  it("treats a bare key as on", () => {
    assert.equal(stateFromHash("#paused").paused, true);
    assert.equal(stateFromHash("#taa=1").taa, true);
  });
});

describe("hashFromState", () => {
  // The default view has no hash at all, so the plain URL is canonical.
  it("writes nothing for the defaults", () => {
    assert.equal(hashFromState(DEFAULTS), "");
  });

  // Only what differs from the defaults is written, in a fixed order.
  it("lists only the changed switches", () => {
    assert.equal(hashFromState({ ...DEFAULTS, taa: false, paused: true }), "#taa=0&paused=1");
  });

  // Reading back a written hash gives the same state, for every one of
  // the 32 combinations of the five switches.
  it("round-trips every combination", () => {
    const keys = Object.keys(DEFAULTS);
    for (let bits = 0; bits < 32; bits++) {
      const s = Object.fromEntries(keys.map((k, i) => [k, Boolean(bits & (1 << i))]));
      assert.deepEqual(stateFromHash(hashFromState(s)), s);
    }
  });

  // Physical camera lens=<focal35mm>,<ev100> round-trips through stateFromHash and hashFromState.
  it("lens_hash_round_trips", () => {
    const parsed = stateFromHash("#paused=1&lens=26,5.9");
    assert.deepEqual(parsed.lens, { focal35mm: 26, ev100: 5.9 });
    const hash = hashFromState(parsed);
    assert.equal(hash, "#paused=1&lens=26,5.9");
    assert.deepEqual(stateFromHash(hash), parsed);
    assert.equal(stateFromHash("#lens=-5,5.9").lens, undefined);
  });
});

describe("toggled", () => {
  // Pressing a switch flips just that switch and leaves the state passed
  // in untouched.
  it("flips one switch", () => {
    const s = { ...DEFAULTS };
    assert.deepEqual(toggled(s, "taa"), { ...DEFAULTS, taa: false });
    assert.deepEqual(toggled(toggled(s, "paused"), "paused"), DEFAULTS);
    assert.deepEqual(s, DEFAULTS);
  });

  // The heavy moment only switches on: books that fell stay fallen.
  it("never turns the heavy moment back off", () => {
    const once = toggled(DEFAULTS, "heavy");
    assert.equal(once.heavy, true);
    assert.equal(toggled(once, "heavy").heavy, true);
  });
});

describe("scaleFromHash", () => {
  // Defaults to auto when scale is absent, auto, or non-numeric, and clamps numeric scales to 0.5..1.
  it("parses auto and clamps numeric scales", () => {
    assert.equal(scaleFromHash(""), "auto");
    assert.equal(scaleFromHash("#scale=auto"), "auto");
    assert.equal(scaleFromHash("#scale=abc"), "auto");
    assert.equal(scaleFromHash("#scale=0.67"), 0.67);
    assert.equal(scaleFromHash("#scale=0.1"), 0.5);
    assert.equal(scaleFromHash("#scale=2.5"), 1);
    assert.deepEqual(SCALE_PRESETS, ["auto", "1", "0.77", "0.67", "0.5"]);
  });
});

describe("timeFromHash", () => {
  // Parses non-negative simulation timestamps clamped to 10 seconds and rejects invalid inputs.
  it("parses and clamps simulation time parameter", () => {
    assert.equal(timeFromHash(""), null);
    assert.equal(timeFromHash("#t=-1"), null);
    assert.equal(timeFromHash("#t=abc"), null);
    assert.equal(timeFromHash("#t=0.45"), 0.45);
    assert.equal(timeFromHash("#t=25"), 10);
  });
});

describe("hashWithScale", () => {
  // Appends scale to the canonical state hash only when locked to a numeric render scale.
  it("encodes state with optional numeric scale lock", () => {
    assert.equal(hashWithScale(DEFAULTS, "auto"), "");
    assert.equal(hashWithScale(DEFAULTS, 0.67), "#scale=0.67");
    assert.equal(
      hashWithScale({ ...DEFAULTS, heavy: true, paused: true }, 0.67),
      "#heavy=1&paused=1&scale=0.67",
    );
  });
});
