import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { copyForScene } from "./copy.js";
import { hashFromState, sceneDefaultsState, stateFromHash } from "./state.js";

describe("Lightning state", () => {
  // Empty or unknown hash falls back to storm defaults
  it("defaults to storm scene for empty or invalid hash", () => {
    const empty = stateFromHash("");
    assert.equal(empty.scene, "storm");
    assert.equal(empty.eta, copyForScene("storm").defaults.eta);
    assert.equal(empty.seed, copyForScene("storm").defaults.seed);

    const invalid = stateFromHash("#scene=bogus&eta=nan&seed=abc");
    assert.equal(invalid.scene, "storm");
    assert.equal(invalid.eta, copyForScene("storm").defaults.eta);
  });

  // Valid scene hash parses and clamps numeric and boolean parameters
  it("parses and clamps parameters from URL hash", () => {
    const st = stateFromHash(
      "#scene=rod&eta=99&seed=0&rodHeight=50&sphereRadius=5&showSphere=0&showField=1&batch=99",
    );
    assert.equal(st.scene, "rod");
    assert.equal(st.eta, 4.0);
    assert.equal(st.seed, 1);
    assert.equal(st.rodHeight, 30);
    assert.equal(st.sphereRadius, 20);
    assert.equal(st.showSphere, false);
    assert.equal(st.showField, true);
    assert.equal(st.batch, 40);
  });

  // Serialising state to hash and parsing back preserves scene-specific parameters
  it("round-trips storm, rod, eta, and lichtenberg states through hashFromState", () => {
    for (const scene of ["storm", "rod", "eta", "lichtenberg"]) {
      const defaults = copyForScene(scene).defaults;
      const orig = {
        scene,
        eta: 1.4,
        seed: 77,
        rodHeight: defaults.rodHeight,
        sphereRadius: defaults.sphereRadius,
        showSphere: scene === "rod",
        listenerDist: defaults.listenerDist,
        showField: scene === "eta",
        batch: 0,
      };
      const hash = hashFromState(orig);
      assert.ok(hash.startsWith("#"));
      const parsed = stateFromHash(hash);
      assert.equal(parsed.scene, orig.scene);
      assert.equal(parsed.eta, orig.eta);
      assert.equal(parsed.seed, orig.seed);
      assert.equal(parsed.showField, orig.showField);
      assert.equal(parsed.showSphere, orig.showSphere);
    }
  });

  // sceneDefaultsState builds default parameters for each valid preset and falls back to storm
  it("builds default state objects for valid presets and unknown names", () => {
    const rod = sceneDefaultsState("rod");
    assert.equal(rod.scene, "rod");
    assert.equal(rod.showSphere, true);
    assert.equal(rod.batch, 0);

    const fallback = sceneDefaultsState("invalid");
    assert.equal(fallback.scene, "storm");
  });
});
