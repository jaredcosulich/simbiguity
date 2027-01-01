import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_CYLINDER_RE, MAX_CYLINDER_RE, MIN_CYLINDER_RE, POOL_VIEWS, RESOLUTIONS, SMOKE_VIEWS,
  SOLVERS, TANK_PRESETS, VIEWS, buildOptionsFor, hashForViewChange, hashFromState,
  hashWithTankPreset, isPixelView, isShownFor, isSurfaceView, solverOptionsFromHash, stateFromHash,
  tankPresetFromHash,
} from "./state.js";

describe("POOL_VIEWS", () => {
  // The three liquid views are tabs too, after the air views, in the order the page shows them.
  it("lists the liquid views, all of them tabs", () => {
    assert.deepEqual([...SMOKE_VIEWS], ["candle", "draught", "kettle"]);
    assert.deepEqual([...POOL_VIEWS], ["fill", "drain", "ripple"]);
    for (const v of POOL_VIEWS) assert.ok(VIEWS.includes(v));
  });
});

describe("isSurfaceView and isPixelView", () => {
  // The liquid views default to 3D free-surface meshes via ReplaceMesh; 2D pixel mode covers the stir tank and liquid views when slice2d is enabled.
  it("picks 3D liquid surface views by default and pixel views for tank or 2D slice mode", () => {
    for (const v of ["fill", "drain", "ripple"]) {
      assert.equal(isSurfaceView(v), true);
      assert.equal(isSurfaceView(v, true), false);
      assert.equal(isPixelView(v), false);
      assert.equal(isPixelView(v, true), true);
    }
    assert.equal(isPixelView("tank"), true);
    assert.equal(isSurfaceView("tank"), false);
    for (const v of ["candle", "draught", "kettle", "nope"]) {
      assert.equal(isSurfaceView(v), false);
      assert.equal(isPixelView(v), false);
      assert.equal(isPixelView(v, true), false);
    }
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
  // Missing or invalid overrides default to standard resolution, multigrid solver, 3D surface mode, and debug off.
  it("defaults to standard multigrid with debug and slice2d off", () => {
    assert.deepEqual([...RESOLUTIONS], ["standard", "fine", "64"]);
    assert.deepEqual([...SOLVERS], ["multigrid", "mic0"]);
    assert.deepEqual(solverOptionsFromHash(""), {
      resolution: "standard", solver: "multigrid", debugBand: false, slice2d: false,
    });
    assert.deepEqual(solverOptionsFromHash("#res=huge&solver=foo&debug=0"), {
      resolution: "standard", solver: "multigrid", debugBand: false, slice2d: false,
    });
  });

  // Valid res, solver, slice=2d and debug=1 flags in the hash are parsed cleanly.
  it("reads valid resolution, solver, slice2d and debug overrides", () => {
    assert.deepEqual(solverOptionsFromHash("#view=fill&res=64&solver=mic0&debug=1"), {
      resolution: "64", solver: "mic0", debugBand: true, slice2d: true,
    });
    assert.deepEqual(solverOptionsFromHash("#view=drain&slice=2d"), {
      resolution: "standard", solver: "multigrid", debugBand: false, slice2d: true,
    });
  });
});

describe("buildOptionsFor", () => {
  // 3D rooms map standard/fine/64 to nx 24/48/64; liquid views map to 3D surface options by default and include narrowBand 3 in 2D slice mode.
  it("maps view, resolution, solver and slice mode to bridge factory options", () => {
    assert.deepEqual(buildOptionsFor("candle", "standard", "multigrid"), { nx: 24, preconditioner: "multigrid" });
    assert.deepEqual(buildOptionsFor("kettle", "fine", "mic0"), { nx: 48, preconditioner: "mic0" });
    assert.deepEqual(buildOptionsFor("draught", "64", "multigrid"), { nx: 64, preconditioner: "multigrid" });
    assert.deepEqual(buildOptionsFor("tank", "fine", "mic0"), { scale: 2, preconditioner: "mic0" });
    assert.deepEqual(buildOptionsFor("fill", "standard", "multigrid"), {
      scale: 1, preconditioner: "multigrid",
    });
    assert.deepEqual(buildOptionsFor("fill", "standard", "multigrid", true), {
      scale: 1, preconditioner: "multigrid", narrowBand: 3,
    });
    assert.deepEqual(buildOptionsFor("ripple", "64", "bad", true), {
      scale: 2, preconditioner: "multigrid", narrowBand: 3,
    });
  });
});

describe("tankPresetFromHash and cylinder hash helpers", () => {
  // Defaults to the stir preset at Re 100 and clamps cylinder Reynolds numbers to 40 through 150.
  it("parses and clamps tank preset and Reynolds number from hash and search", () => {
    assert.deepEqual([...TANK_PRESETS], ["stir", "cylinder"]);
    assert.equal(MIN_CYLINDER_RE, 40);
    assert.equal(MAX_CYLINDER_RE, 150);
    assert.equal(DEFAULT_CYLINDER_RE, 100);
    assert.deepEqual(tankPresetFromHash(""), { preset: "stir", re: 100 });
    assert.deepEqual(tankPresetFromHash("#view=tank&preset=cylinder&re=150"), { preset: "cylinder", re: 150 });
    assert.deepEqual(tankPresetFromHash("#view=tank&preset=cylinder&re=10"), { preset: "cylinder", re: 40 });
    assert.deepEqual(tankPresetFromHash("#view=tank&preset=cylinder&re=999"), { preset: "cylinder", re: 150 });
    assert.deepEqual(tankPresetFromHash("#view=tank&preset=unknown&re=abc"), { preset: "stir", re: 100 });
    assert.deepEqual(tankPresetFromHash("", "?preset=cylinder&re=65.4"), { preset: "cylinder", re: 65 });
  });

  // Updates tank preset hash params while stripping swirl in cylinder mode and preserving unrelated overrides.
  it("serializes tank preset changes and view navigation hashes", () => {
    assert.equal(
      hashWithTankPreset("#view=tank&swirl=1&res=fine", { preset: "cylinder", re: 120 }),
      "#view=tank&res=fine&preset=cylinder&re=120",
    );
    assert.equal(
      hashWithTankPreset("#view=tank&preset=cylinder&re=120&res=fine", { preset: "stir", re: 100 }),
      "#view=tank&res=fine",
    );
    assert.equal(
      hashForViewChange("#view=candle&sim=cpu&res=fine", { view: "tank", warm: 0, swirl: false }, { preset: "cylinder", re: 100 }),
      "#view=tank&sim=cpu&res=fine&preset=cylinder&re=100",
    );
    assert.equal(
      hashForViewChange("#view=tank&preset=cylinder&re=100", { view: "candle", warm: 0, swirl: false }, { preset: "cylinder", re: 100 }),
      "",
    );
  });
});
