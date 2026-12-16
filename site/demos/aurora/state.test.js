import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns default quiet preset parameters for empty or unknown hashes.
  it("defaults to quiet preset state on empty or invalid hash", () => {
    assert.deepEqual(stateFromHash(""), {
      preset: "quiet",
      kp: PRESET_INFO.quiet.defaultKp,
      e0: PRESET_INFO.quiet.defaultE0,
      t: 0.0,
      still: false,
      cam: null,
    });
    assert.equal(stateFromHash("#preset=unknown").preset, "quiet");
  });

  // Parses and clamps preset, Kp, E0, elapsed time, still flag, and camera coordinates.
  it("parses and clamps preset kp e0 t still and cam parameters", () => {
    assert.deepEqual(
      stateFromHash("#preset=substorm&kp=12&e0=0.05&t=99&still=1&cam=10,15,50"),
      {
        preset: "substorm",
        kp: 9.0,
        e0: 0.3,
        t: 60.0,
        still: true,
        cam: [10, 15, 50],
      },
    );
    assert.deepEqual(
      stateFromHash("#scene=dipole&kp=-2&e0=25&play=0&cam=bad"),
      {
        preset: "dipole",
        kp: 0.0,
        e0: 15.0,
        t: 0.0,
        still: true,
        cam: null,
      },
    );
  });
});

describe("hashFromState", () => {
  // Emits compact preset hash for defaults and round-trips customized aurora state.
  it("encodes compact defaults and round-trips customized aurora state", () => {
    assert.equal(hashFromState(stateFromHash("")), "#preset=quiet");
    const custom = {
      preset: "sar",
      kp: 6.2,
      e0: 1.25,
      t: 0.0,
      still: true,
      cam: null,
    };
    const encoded = hashFromState(custom);
    assert.ok(encoded.startsWith("#preset=sar"));
    assert.deepEqual(stateFromHash(encoded), custom);
  });
});
