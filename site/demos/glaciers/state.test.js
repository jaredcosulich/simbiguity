import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns default grow scenario parameters for empty or unknown scene hashes.
  it("defaults to grow scenario state on empty or invalid hash", () => {
    assert.deepEqual(stateFromHash(""), {
      scene: "grow",
      ela: SCENE_INFO.grow.defaultEla,
      grad: SCENE_INFO.grow.defaultGrad,
      warming: SCENE_INFO.grow.defaultWarming,
      hideIce: false,
      still: false,
    });
    assert.equal(stateFromHash("#scene=unknown").scene, "grow");
  });

  // Parses scene, clamped ELA, balance gradient, warming anomaly, hideIce, and still flags.
  it("parses and clamps ela gradient warming hideIce and still flags", () => {
    assert.deepEqual(
      stateFromHash("#scene=carve&ela=9999&grad=0.5&warming=-10&hideIce=1&still=1"),
      {
        scene: "carve",
        ela: 3400,
        grad: 0.014,
        warming: -3.0,
        hideIce: true,
        still: true,
      },
    );
    assert.deepEqual(
      stateFromHash("#scene=retreat&ela=1000&grad=0.0001&warming=9"),
      {
        scene: "retreat",
        ela: 2100,
        grad: 0.002,
        warming: 5.0,
        hideIce: false,
        still: false,
      },
    );
  });
});

describe("hashFromState", () => {
  // Emits compact scene hash for defaults and round-trips customized climate parameters.
  it("encodes compact defaults and round-trips customized glacier state", () => {
    assert.equal(hashFromState(stateFromHash("")), "#scene=grow");
    const custom = {
      scene: "retreat",
      ela: 2950,
      grad: 0.0085,
      warming: 3.4,
      hideIce: true,
      still: true,
    };
    const encoded = hashFromState(custom);
    assert.ok(encoded.startsWith("#scene=retreat"));
    assert.deepEqual(stateFromHash(encoded), custom);
  });
});
