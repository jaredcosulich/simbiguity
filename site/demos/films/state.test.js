import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns default bubble state when given an empty or missing hash.
  it("parses defaults for empty hash", () => {
    const s = stateFromHash("");
    assert.equal(s.scene, "bubble");
    assert.equal(s.ratio, 1.0);
    assert.equal(s.evap, SCENE_INFO.bubble.evap);
    assert.equal(s.seed, 42);
    assert.equal(s.fixedTime, null);
    assert.equal(s.still, false);
    assert.equal(s.popped, false);
  });

  // Clamps out-of-range numeric parameters and falls back to bubble on unknown scene names.
  it("clamps numeric bounds and falls back on unknown scenes", () => {
    const s = stateFromHash("#scene=bogus&ratio=9.9&evap=-5&seed=0&t=999&yaw=99&pitch=-9&dist=0.1&pop=1");
    assert.equal(s.scene, "bubble");
    assert.equal(s.ratio, 1.5);
    assert.equal(s.evap, 0);
    assert.equal(s.seed, 1);
    assert.equal(s.fixedTime, 240);
    assert.equal(s.still, true);
    assert.equal(s.popped, true);
    assert.equal(s.pitch, -1.5);
    assert.equal(s.dist, 0.65);
  });

  // Parses valid catenoid and foam scene parameters accurately.
  it("parses valid catenoid and camera overrides", () => {
    const s = stateFromHash("#scene=catenoid&ratio=1.38&seed=7&t=1.2&yaw=0.4&pitch=0.2&dist=1.8");
    assert.equal(s.scene, "catenoid");
    assert.equal(s.ratio, 1.38);
    assert.equal(s.seed, 7);
    assert.equal(s.fixedTime, 1.2);
    assert.equal(s.still, true);
    assert.equal(s.yaw, 0.4);
    assert.equal(s.pitch, 0.2);
    assert.equal(s.dist, 1.8);
  });
});

describe("hashFromState", () => {
  // Serialises catenoid ratio and non-default bubble evaporation cleanly back to URL hashes.
  it("serialises scene state cleanly to hash strings", () => {
    assert.equal(hashFromState({ scene: "bubble", evap: SCENE_INFO.bubble.evap, ratio: 1.0 }), "#scene=bubble");
    assert.equal(hashFromState({ scene: "bubble", evap: 12.5, ratio: 1.0 }), "#scene=bubble&evap=12.5");
    assert.equal(hashFromState({ scene: "catenoid", evap: 3.5, ratio: 1.4 }), "#scene=catenoid&ratio=1.40");
    assert.equal(hashFromState({ scene: "plateau", evap: 3.5, ratio: 1.0 }), "#scene=plateau");
  });

  // Physical camera lens=<focal35mm>,<ev100> round-trips through stateFromHash and hashFromState.
  it("lens_hash_round_trips", () => {
    const parsed = stateFromHash("#scene=catenoid&ratio=1.20&lens=26,5.9");
    assert.deepEqual(parsed.lens, { focal35mm: 26, ev100: 5.9 });
    const hash = hashFromState(parsed);
    assert.equal(hash, "#scene=catenoid&ratio=1.20&lens=26,5.9");
    assert.deepEqual(stateFromHash(hash).lens, { focal35mm: 26, ev100: 5.9 });
    assert.equal(stateFromHash("#lens=bad").lens, undefined);
  });
});
