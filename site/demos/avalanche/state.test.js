import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns default dry-snow preset parameters for empty or unknown hashes.
  it("defaults to dry preset state on empty or invalid hash", () => {
    const dry = PRESET_INFO.dry;
    assert.deepEqual(stateFromHash(""), {
      preset: "dry",
      mu: dry.defaultMu,
      xi: dry.defaultXi,
      slab: dry.defaultSlab,
      t: dry.defaultWarmup,
      entrainment: dry.defaultEntrainment,
      still: false,
      clickMode: dry.defaultClickMode,
      cam: null,
    });
    assert.equal(stateFromHash("#preset=unknown").preset, "dry");
  });

  // Parses and clamps preset, mu, xi, slab, elapsed time, entrainment, click mode, and camera coordinates.
  it("parses and clamps preset mu xi slab t entrainment click and cam parameters", () => {
    assert.deepEqual(
      stateFromHash("#preset=wet&mu=2.0&xi=50&slab=9.0&t=99&entrainment=0&still=1&click=berm&cam=0.7,0.4,19"),
      {
        preset: "wet",
        mu: 0.7,
        xi: 150,
        slab: 5.0,
        t: 40.0,
        entrainment: false,
        still: true,
        clickMode: "berm",
        cam: [0.7, 0.4, 19],
      },
    );
    assert.deepEqual(
      stateFromHash("#scene=rock&mu=0.01&xi=9000&slab=0.1&t=-5&play=0&cam=bad"),
      {
        preset: "rock",
        mu: 0.08,
        xi: 3500,
        slab: 0.8,
        t: 0.0,
        entrainment: false,
        still: true,
        clickMode: "slab",
        cam: null,
      },
    );
  });
});

describe("hashFromState", () => {
  // Emits compact preset hash for defaults and round-trips customized avalanche state.
  it("encodes compact defaults and round-trips customized avalanche state", () => {
    assert.equal(hashFromState(stateFromHash("")), "#preset=dry");
    const custom = {
      preset: "berm",
      mu: 0.22,
      xi: 1400,
      slab: 3.4,
      t: PRESET_INFO.berm.defaultWarmup,
      entrainment: false,
      still: true,
      clickMode: PRESET_INFO.berm.defaultClickMode,
      cam: null,
    };
    const encoded = hashFromState(custom);
    assert.ok(encoded.startsWith("#preset=berm"));
    assert.ok(encoded.includes("mu=0.220"));
    assert.ok(encoded.includes("xi=1400"));
    assert.ok(encoded.includes("slab=3.4"));
    assert.ok(encoded.includes("entrainment=0"));
    assert.ok(encoded.includes("still=1"));
    assert.deepEqual(stateFromHash(encoded), custom);
  });
});
