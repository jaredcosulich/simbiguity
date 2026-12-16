import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Defaults to the ridge preset with its canonical speed, direction, and roughness.
  it("defaults to ridge preset when hash is empty or invalid", () => {
    const def = stateFromHash("");
    assert.equal(def.scene, "ridge");
    assert.equal(def.speed, SCENE_INFO.ridge.defaultSpeed);
    assert.equal(def.dir, SCENE_INFO.ridge.defaultDir);
    assert.equal(def.roughness, SCENE_INFO.ridge.defaultRoughness);
    assert.equal(def.still, false);

    const invalid = stateFromHash("#scene=unknown&speed=999");
    assert.equal(invalid.scene, "ridge");
    assert.equal(invalid.speed, 25);
  });

  // Parses all four scenarios and clamps speed, direction, roughness, and still flag.
  it("parses valid scene slugs and clamps numeric parameters", () => {
    const s = stateFromHash("#scene=forest&speed=14.5&dir=405&z0=1.2&still=1");
    assert.equal(s.scene, "forest");
    assert.equal(s.speed, 14.5);
    assert.equal(s.dir, 45);
    assert.equal(s.roughness, 1.2);
    assert.equal(s.still, true);

    const calm = stateFromHash("#scene=calm");
    assert.equal(calm.scene, "calm");
    assert.equal(calm.speed, SCENE_INFO.calm.defaultSpeed);
  });
});

describe("hashFromState", () => {
  // Omits default ridge values and round-trips non-default overrides cleanly.
  it("serializes only non-default parameters and round-trips", () => {
    const def = stateFromHash("");
    assert.equal(hashFromState(def), "");

    const custom = { scene: "gusty", speed: 16.0, dir: 210, roughness: 0.1, still: true };
    const hash = hashFromState(custom);
    assert.ok(hash.includes("scene=gusty"));
    assert.ok(hash.includes("speed=16.0"));
    assert.ok(hash.includes("still=1"));
    assert.deepEqual(stateFromHash(hash), custom);
  });
});
