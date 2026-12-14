import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Defaults to the barchans preset with its canonical material, wind, and still flag when hash is empty or invalid.
  it("defaults to barchans preset when hash is empty or invalid", () => {
    const def = stateFromHash("");
    assert.equal(def.scene, "barchans");
    assert.equal(def.material, SCENE_INFO.barchans.defaultMaterial);
    assert.equal(def.uStar, SCENE_INFO.barchans.defaultUStar);
    assert.equal(def.dir, SCENE_INFO.barchans.defaultDir);
    assert.equal(def.still, false);

    const invalid = stateFromHash("#scene=unknown&mat=invalid&ustar=9.5&dir=-90");
    assert.equal(invalid.scene, "barchans");
    assert.equal(invalid.material, "sand");
    assert.equal(invalid.uStar, 0.8);
    assert.equal(invalid.dir, 270);
  });

  // Parses all four scenarios, clamps friction velocity into 0..0.8, wraps direction, and reads still=1.
  it("parses valid scene slugs and clamps numeric parameters", () => {
    const snow = stateFromHash("#scene=snowfence&mat=old-snow&ustar=0.55&dir=405&still=1");
    assert.equal(snow.scene, "snowfence");
    assert.equal(snow.material, "old-snow");
    assert.equal(snow.uStar, 0.55);
    assert.equal(snow.dir, 45);
    assert.equal(snow.still, true);

    const thresh = stateFromHash("#scene=threshold");
    assert.equal(thresh.scene, "threshold");
    assert.equal(thresh.uStar, SCENE_INFO.threshold.defaultUStar);

    const rev = stateFromHash("#scene=reversal&ustar=-0.5");
    assert.equal(rev.scene, "reversal");
    assert.equal(rev.uStar, 0);
    assert.equal(rev.dir, SCENE_INFO.reversal.defaultDir);
  });
});

describe("hashFromState", () => {
  // Omits default barchans parameters and round-trips non-default overrides cleanly.
  it("serializes only non-default parameters and round-trips", () => {
    const def = stateFromHash("");
    assert.equal(hashFromState(def), "");

    const custom = {
      scene: "snowfence",
      material: "old-snow",
      uStar: 0.62,
      dir: 180,
      still: true,
    };
    const hash = hashFromState(custom);
    assert.ok(hash.includes("scene=snowfence"));
    assert.ok(hash.includes("mat=old-snow"));
    assert.ok(hash.includes("ustar=0.62"));
    assert.ok(hash.includes("dir=180"));
    assert.ok(hash.includes("still=1"));
    assert.deepEqual(stateFromHash(hash), custom);
  });
});
