import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { DEFAULT_STATE, hashFromState, SCENES, stateFromHash } from "./state.js";

describe("Quakes state", () => {
  // Empty or invalid URL hashes fall back cleanly to default 3D valley town state
  it("defaults to valley town scene for empty or malformed hashes", () => {
    const empty = stateFromHash("");
    assert.equal(empty.scene, DEFAULT_STATE.scene);
    assert.equal(empty.scene, "town");
    assert.equal(empty.blocks, 1);
    assert.equal(empty.speed, DEFAULT_STATE.speed);
    assert.equal(empty.timeScale, DEFAULT_STATE.timeScale);
    assert.equal(empty.visualGain, DEFAULT_STATE.visualGain);
    assert.equal(empty.cameraView, "near");
    assert.equal(empty.play, true);

    const bad = stateFromHash("#scene=bogus&blocks=abc&speed=nan&alpha=nope");
    assert.equal(bad.scene, "town");
    assert.equal(bad.blocks, 1);
    assert.equal(bad.alpha, DEFAULT_STATE.alpha);
  });

  // Clamps out-of-range numeric parameters and disables autoplay when steps are specified
  it("parses and clamps parameters from URL hash", () => {
    const st = stateFromHash(
      "#scene=triangulate&blocks=99&speed=5.0&alpha=0.5&mag=9.9&slow=9.0&gain=99&cam=far&tool=station&ex=500&ey=-500&seed=0&steps=5000",
    );
    assert.equal(st.scene, "triangulate");
    assert.equal(st.blocks, 16);
    assert.equal(st.speed, 1.0);
    assert.equal(st.alpha, 0.24);
    assert.equal(st.magnitude, 8.0);
    assert.equal(st.timeScale, 1.0);
    assert.equal(st.visualGain, 30);
    assert.equal(st.cameraView, "far");
    assert.equal(st.tool, "station");
    assert.equal(st.epiX, 85);
    assert.equal(st.epiY, -85);
    assert.equal(st.seed, 1);
    assert.equal(st.steps, 2000);
    assert.equal(st.play, false);
  });

  // Round-trips every scene configuration cleanly through hashFromState and stateFromHash
  it("round-trips all five quakes scenes cleanly", () => {
    for (const scene of SCENES) {
      const orig = {
        scene,
        blocks: scene === "block" ? 12 : 1,
        speed: 0.22,
        alpha: 0.2,
        magnitude: 6.4,
        timeScale: 0.5,
        visualGain: 15,
        cameraView: scene === "town" ? "far" : "near",
        tool: "trigger",
        seed: 77,
        steps: 120,
        epiX: 24,
        epiY: -18,
        play: false,
      };
      const hash = hashFromState(orig);
      assert.ok(hash.startsWith("#"));
      const parsed = stateFromHash(hash);
      assert.equal(parsed.scene, scene);
      assert.equal(parsed.seed, 77);
      assert.equal(parsed.steps, 120);
      assert.equal(parsed.timeScale, 0.5);
      assert.equal(parsed.visualGain, 15);
      assert.equal(parsed.play, false);
      if (scene === "block") assert.equal(parsed.blocks, 12);
      if (scene === "ofc") assert.equal(parsed.alpha, 0.2);
      if (scene === "triangulate") {
        assert.equal(parsed.epiX, 24);
        assert.equal(parsed.epiY, -18);
      }
      if (scene === "waves" || scene === "town") assert.equal(parsed.magnitude, 6.4);
      if (scene === "town") assert.equal(parsed.cameraView, "far");
    }
  });
});
