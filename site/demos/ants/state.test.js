import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { DEFAULT_STATE, hashFromState, SCENES, stateFromHash } from "./state.js";

describe("Ants state", () => {
  // Empty or bogus hash falls back cleanly to double-bridge defaults
  it("defaults to double-bridge for empty or unknown hashes", () => {
    const empty = stateFromHash("");
    assert.equal(empty.scene, DEFAULT_STATE.scene);
    assert.equal(empty.ratio, DEFAULT_STATE.ratio);
    assert.equal(empty.evap, DEFAULT_STATE.evap);
    assert.equal(empty.play, true);

    const bad = stateFromHash("#scene=nope&ratio=nan&evap=abc&steps=xyz");
    assert.equal(bad.scene, "double-bridge");
    assert.equal(bad.ratio, DEFAULT_STATE.ratio);
    assert.equal(bad.evap, DEFAULT_STATE.evap);
    assert.equal(bad.steps, 0);
  });

  // Parses and clamps numeric, seed, steps, moveFood, and play parameters
  it("parses and clamps all parameters from URL hash", () => {
    const st = stateFromHash(
      "#scene=foraging&ratio=9.9&evap=0.9&sensor=99&mu=0.1&seed=0&steps=5000&moveFood=1",
    );
    assert.equal(st.scene, "foraging");
    assert.equal(st.ratio, 2.5);
    assert.equal(st.evap, 0.25);
    assert.equal(st.sensor, 10.0);
    assert.equal(st.mu, 0.5);
    assert.equal(st.seed, 1);
    assert.equal(st.steps, 1500);
    assert.equal(st.moveFood, true);
    assert.equal(st.play, false);
  });

  // Slime mould uses higher default evaporation and sensor distance when unspecified
  it("applies slime-mould scene defaults when parameters are omitted", () => {
    const st = stateFromHash("#scene=slime-mould");
    assert.equal(st.scene, "slime-mould");
    assert.equal(st.evap, 0.055);
    assert.equal(st.sensor, 6.0);
    assert.equal(st.play, true);
  });

  // Round-trips all four scenes through hashFromState and stateFromHash
  it("round-trips every scene state cleanly", () => {
    for (const scene of SCENES) {
      const orig = {
        scene,
        ratio: 1.8,
        evap: scene === "slime-mould" ? 0.06 : 0.018,
        sensor: 7.0,
        mu: 1.2,
        seed: 99,
        steps: 120,
        moveFood: scene === "foraging",
        play: false,
      };
      const hash = hashFromState(orig);
      assert.ok(hash.startsWith("#"));
      const parsed = stateFromHash(hash);
      assert.equal(parsed.scene, orig.scene);
      assert.equal(parsed.seed, orig.seed);
      assert.equal(parsed.steps, orig.steps);
      assert.equal(parsed.play, orig.play);
      if (scene === "double-bridge") assert.equal(parsed.ratio, orig.ratio);
      if (scene === "slime-mould") assert.equal(parsed.sensor, orig.sensor);
      if (scene === "maze") assert.equal(parsed.mu, orig.mu);
      if (scene === "foraging") assert.equal(parsed.moveFood, true);
    }
  });
});
