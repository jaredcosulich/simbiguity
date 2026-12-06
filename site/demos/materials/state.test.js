import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DISTANCES, hashFromState, luxAt, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default view: one bulb, 1 m above the spheres, no ninth-light test.
  it("defaults to one bulb at one metre", () => {
    assert.deepEqual(stateFromHash(""), { distance: 1, lights: 1, ninth: false });
  });

  // Every option the page offers can be read back from a shared link.
  it("reads distance, lights and the ninth flag", () => {
    assert.deepEqual(stateFromHash("#d=2&lights=8&ninth"), { distance: 2, lights: 8, ninth: true });
  });

  // Nonsense or out-of-range values fall back to defaults instead of breaking the scene: no zero distance, no ninth light via the hash.
  it("falls back on bad values", () => {
    assert.deepEqual(stateFromHash("#d=0&lights=9"), { distance: 1, lights: 1, ninth: false });
    assert.deepEqual(stateFromHash("#d=abc&lights=-3"), { distance: 1, lights: 1, ninth: false });
    assert.equal(stateFromHash("#d=50").distance, 1);
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the plain page URL has no hash at all.
  it("omits defaults", () => {
    assert.equal(hashFromState({ distance: 1, lights: 1, ninth: false }), "");
  });

  // Writing a state and reading it back gives the same state, so links round-trip.
  it("round-trips through stateFromHash", () => {
    for (const s of [{ distance: 2, lights: 1, ninth: false }, { distance: 1, lights: 8, ninth: true }]) {
      assert.deepEqual(stateFromHash(hashFromState(s)), s);
    }
  });
});

describe("luxAt", () => {
  // An 800 lm bulb shines 800 / 4π ≈ 63.66 cd; 1 m away that is 63.66 lx.
  it("matches the hand calculation at one metre", () => {
    assert.ok(Math.abs(luxAt(800, 1) - 63.662) < 1e-3);
  });

  // Twice as far gets a quarter of the light: the inverse-square law.
  it("quarters at twice the distance", () => {
    assert.ok(Math.abs(luxAt(800, 2) / luxAt(800, 1) - 0.25) < 1e-12);
  });
});

describe("DISTANCES", () => {
  // The page offers exactly the two distances the plan's scenarios compare.
  it("offers one and two metres", () => {
    assert.deepEqual([...DISTANCES], [1, 2]);
  });
});
