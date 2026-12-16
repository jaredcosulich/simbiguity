import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns default channel basalt parameters for empty or unknown scene hashes.
  it("defaults to channel basalt state on empty or invalid hash", () => {
    assert.deepEqual(stateFromHash(""), {
      scene: "channel",
      lava: "basalt",
      effusion: SCENE_INFO.channel.defaultEffusion,
      temp: SCENE_INFO.channel.defaultTemp,
      still: false,
    });
    assert.equal(stateFromHash("#scene=bogus&lava=granite").scene, "channel");
    assert.equal(stateFromHash("#scene=bogus&lava=granite").lava, "basalt");
  });

  // Parses scene, lava kind, clamped effusion, rounded 5 K temp, and still flag.
  it("parses and clamps effusion temperature lava kind and still flag", () => {
    assert.deepEqual(
      stateFromHash("#scene=stall&lava=andesite&effusion=99&temp=1200&still=1"),
      {
        scene: "stall",
        lava: "andesite",
        effusion: 40,
        temp: 1220,
        still: true,
      },
    );
    assert.deepEqual(
      stateFromHash("#scene=compare&effusion=-5&temp=1468"),
      {
        scene: "compare",
        lava: "basalt",
        effusion: 0,
        temp: 1470,
        still: false,
      },
    );
  });
});

describe("hashFromState", () => {
  // Omits default fields for canonical channel state and round-trips customized states.
  it("omits defaults and round-trips customized lava demo state", () => {
    assert.equal(hashFromState(stateFromHash("")), "");
    const custom = {
      scene: "compare",
      lava: "andesite",
      effusion: 24,
      temp: 1320,
      still: true,
    };
    const encoded = hashFromState(custom);
    assert.ok(encoded.startsWith("#"));
    assert.deepEqual(stateFromHash(encoded), custom);
  });
});
