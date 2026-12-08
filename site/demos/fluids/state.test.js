import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  POOL_VIEWS, RESOLUTIONS, SOLVERS, VIEWS, buildOptionsFor, hashFromState, isPixelView,
  isShownFor, solverOptionsFromHash, stateFromHash,
} from "./state.js";

describe("POOL_VIEWS", () => {
  // The three liquid views are tabs too, after the air views, in the order the page shows them.
  it("lists the liquid views, all of them tabs", () => {
    assert.deepEqual([...POOL_VIEWS], ["fill", "drain", "ripple"]);
    for (const v of POOL_VIEWS) assert.ok(VIEWS.includes(v));
  });
});

describe("isPixelView", () => {
  // The stir tank and the liquid views are pictures drawn by Rust; the smoke rooms are drawn in 3D.
  it("picks the views drawn as pixels", () => {
    for (const v of ["tank", "fill", "drain", "ripple"]) assert.equal(isPixelView(v), true);
    for (const v of ["candle", "draught", "kettle", "nope"]) assert.equal(isPixelView(v), false);
  });
});

describe("isShownFor", () => {
  // A part marked for one view shows only on that view.
  it("matches a single view", () => {
    assert.equal(isShownFor("tank", "tank"), true);
    assert.equal(isShownFor("tank", "candle"), false);
  });

  // A part can belong to several views, listed with spaces, and a view name inside another does not count.
  it("matches any view in a list, whole words only", () => {
    assert.equal(isShownFor("fill drain", "drain"), true);
    assert.equal(isShownFor("fill drain", "ripple"), false);
    assert.equal(isShownFor("candle draught", "and"), false);
  });

  // A missing mark shows on no view at all.
  it("shows nothing for an empty mark", () => {
    assert.equal(isShownFor("", "candle"), false);
    assert.equal(isShownFor(undefined, "candle"), false);
  });
});

describe("stateFromHash", () => {
  // An empty link opens the first tab, the candle, with no warm-up.
  it("defaults to the candle", () => {
    assert.deepEqual(stateFromHash(""), { view: "candle", warm: 0, swirl: false });
    assert.deepEqual(stateFromHash(undefined), { view: "candle", warm: 0, swirl: false });
  });

  // Each view name in the hash opens that view.
  it("reads every known view", () => {
    for (const view of VIEWS) assert.equal(stateFromHash(`#view=${view}`).view, view);
  });

  // A misspelt or unknown view falls back to the candle rather than a blank page.
  it("falls back on an unknown view", () => {
    assert.equal(stateFromHash("#view=volcano").view, "candle");
  });

  // Warm-up seconds are read, negatives and junk become 0, and huge values are capped at 20 s.
  it("reads and caps the warm-up", () => {
    assert.equal(stateFromHash("#warm=4").warm, 4);
    assert.equal(stateFromHash("#warm=-3").warm, 0);
    assert.equal(stateFromHash("#warm=abc").warm, 0);
    assert.equal(stateFromHash("#warm=500").warm, 20);
  });

  // Only the tank can be set swirling; on a room the flag is ignored.
  it("reads swirl for the tank only", () => {
    assert.equal(stateFromHash("#view=tank&swirl=1").swirl, true);
    assert.equal(stateFromHash("#view=kettle&swirl=1").swirl, false);
  });
});

describe("hashFromState", () => {
  // The default state needs no hash at all, so the plain page URL stays clean.
  it("is empty for the default view", () => {
    assert.equal(hashFromState({ view: "candle", warm: 0, swirl: false }), "");
  });

  // Every state written to the hash reads back the same: links round-trip.
  it("round-trips fluids views through the hash", () => {
    const states = [
      { view: "draught", warm: 0, swirl: false },
      { view: "tank", warm: 3, swirl: true },
      { view: "kettle", warm: 4, swirl: false },
    ];
    for (const s of states) assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});

describe("solverOptionsFromHash", () => {
  // Missing or invalid overrides default to standard resolution, multigrid solver, and debug off.
  it("defaults to standard multigrid with debug off", () => {
    assert.deepEqual([...RESOLUTIONS], ["standard", "fine", "64"]);
    assert.deepEqual([...SOLVERS], ["multigrid", "mic0"]);
    assert.deepEqual(solverOptionsFromHash(""), { resolution: "standard", solver: "multigrid", debugBand: false });
    assert.deepEqual(solverOptionsFromHash("#res=huge&solver=foo&debug=0"), {
      resolution: "standard", solver: "multigrid", debugBand: false,
    });
  });

  // Valid res, solver and debug flags in the hash are parsed cleanly.
  it("reads valid resolution, solver and debug overrides", () => {
    assert.deepEqual(solverOptionsFromHash("#view=fill&res=64&solver=mic0&debug=1"), {
      resolution: "64", solver: "mic0", debugBand: true,
    });
  });
});

describe("buildOptionsFor", () => {
  // 3D rooms map standard/fine/64 to nx 24/48/64, while pixel views map to scale 1 or 2 and pools include narrowBand 3.
  it("maps view, resolution and solver to bridge factory options", () => {
    assert.deepEqual(buildOptionsFor("candle", "standard", "multigrid"), { nx: 24, preconditioner: "multigrid" });
    assert.deepEqual(buildOptionsFor("kettle", "fine", "mic0"), { nx: 48, preconditioner: "mic0" });
    assert.deepEqual(buildOptionsFor("draught", "64", "multigrid"), { nx: 64, preconditioner: "multigrid" });
    assert.deepEqual(buildOptionsFor("tank", "fine", "mic0"), { scale: 2, preconditioner: "mic0" });
    assert.deepEqual(buildOptionsFor("fill", "standard", "multigrid"), {
      scale: 1, preconditioner: "multigrid", narrowBand: 3,
    });
    assert.deepEqual(buildOptionsFor("ripple", "64", "bad"), {
      scale: 2, preconditioner: "multigrid", narrowBand: 3,
    });
  });
});
