import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  SCENE_PRESETS,
  STEP_DT,
  formatHash,
  parseHash,
  stateForScene,
  stepsForTime,
} from "./state.js";

describe("stateForScene", () => {
  // Returns a fresh mutable copy of the requested scene preset or defaults to well-mixed.
  it("returns presets for known scenes and falls back to well-mixed", () => {
    const vax = stateForScene("vaccination");
    assert.equal(vax.scene, "vaccination");
    assert.equal(vax.network, "scale-free");
    assert.equal(vax.vax, 0.2);

    vax.r0 = 4.0;
    assert.equal(SCENE_PRESETS.vaccination.r0, 2.6);

    const fallback = stateForScene("nonexistent");
    assert.equal(fallback.scene, "well-mixed");
  });
});

describe("parseHash", () => {
  // Parses and clamps valid hash parameters while ignoring malformed values.
  it("parses and clamps all hash parameters cleanly", () => {
    const st = parseHash(
      "#scene=distancing&network=small-world&strategy=ring&r0=9.5&vax=0.99&dist=0.05&isolate=1.4&seed=0&t=250&play=1",
    );
    assert.equal(st.scene, "distancing");
    assert.equal(st.network, "small-world");
    assert.equal(st.strategy, "ring");
    assert.equal(st.r0, 6.0);
    assert.equal(st.vax, 0.85);
    assert.equal(st.dist, 0.2);
    assert.equal(st.isolate, 1.0);
    assert.equal(st.seed, 1);
    assert.equal(st.t, 120.0);
    assert.equal(st.play, true);
  });

  // Falls back to defaults on empty or unknown hashes.
  it("uses well-mixed defaults on empty or invalid hash", () => {
    const st = parseHash("");
    assert.equal(st.scene, "well-mixed");
    assert.equal(st.network, "erdos-renyi");
    assert.equal(st.play, false);

    const bad = parseHash("#scene=bogus&network=tree&r0=abc&play=0");
    assert.equal(bad.scene, "well-mixed");
    assert.equal(bad.network, "erdos-renyi");
    assert.equal(bad.r0, SCENE_PRESETS["well-mixed"].r0);
  });
});

describe("formatHash", () => {
  // Round-trips any valid state object through formatHash and parseHash.
  it("round-trips serialized state through formatHash and parseHash", () => {
    const original = stateForScene("fizzle");
    original.seed = 23;
    original.play = true;
    const hash = formatHash(original);
    assert.ok(hash.startsWith("#scene=fizzle"));
    assert.deepEqual(parseHash(hash), original);
  });
});

describe("stepsForTime", () => {
  // Converts simulated days into capped fixed STEP_DT step counts.
  it("converts target days to clamped integer step counts", () => {
    assert.equal(stepsForTime(0), 0);
    assert.equal(stepsForTime(-5), 0);
    assert.equal(stepsForTime(Number.NaN), 0);
    assert.equal(stepsForTime(10), Math.round(10 / STEP_DT));
    assert.equal(stepsForTime(500), 480);
  });
});
