import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { hashFromState, stateFromHash } from "./state.js";

describe("rivers demo state", () => {
  // stateFromHash falls back to the valley preset with gravel roughness when the hash is empty or invalid
  it("defaults cleanly to valley preset for empty or unknown hash", () => {
    const empty = stateFromHash("");
    assert.equal(empty.scene, "valley");
    assert.equal(empty.manningN, 0.03);
    assert.equal(empty.rain, 0);
    assert.equal(empty.damBreak, false);
    assert.equal(empty.weirHeight, 0);
    assert.equal(empty.overlay, "depth");
    assert.equal(empty.arrows, true);

    const bad = stateFromHash("#scene=volcano&rain=notanumber&manningN=-5");
    assert.equal(bad.scene, "valley");
    assert.equal(bad.rain, 0);
    assert.equal(bad.manningN, 0);
  });

  // stateFromHash parses every scene and clamps numeric parameters within safe physical ranges
  it("parses and clamps all supported hash parameters", () => {
    const dam = stateFromHash("#scene=dam-break&damBreak=1&overlay=froude&arrows=0&warm=4.5");
    assert.equal(dam.scene, "dam-break");
    assert.equal(dam.damBreak, true);
    assert.equal(dam.overlay, "froude");
    assert.equal(dam.arrows, false);
    assert.equal(dam.warm, 4.5);

    const basin = stateFromHash("#scene=basin&rain=900&manningN=0.1");
    assert.equal(basin.scene, "basin");
    assert.equal(basin.rain, 400);
    assert.equal(basin.manningN, 0.1);

    const weir = stateFromHash("#scene=weir");
    assert.equal(weir.scene, "weir");
    assert.equal(weir.overlay, "froude");
    assert.equal(weir.weirHeight, 0.45);
  });

  // hashFromState round-trips non-default state fields cleanly back through stateFromHash
  it("round-trips serialized hash state cleanly", () => {
    const initial = {
      scene: "basin",
      manningN: 0.045,
      rain: 220,
      damBreak: false,
      weirHeight: 0.4,
      overlay: "froude",
      arrows: false,
      warm: 8,
    };
    const hash = hashFromState(initial);
    const parsed = stateFromHash(hash);
    assert.deepEqual(parsed, initial);
  });
});
