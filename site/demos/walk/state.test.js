import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, MAX_STEPS, PLACES, START, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default view: standing at the start, not walking.
  it("gives the start for an empty hash", () => {
    assert.deepEqual(stateFromHash(""), {
      at: { ...START }, walk: 0, steps: 0, wet: 0, push: false, then: null,
    });
  });

  // A full link sets the pose, the walk and how many steps to replay.
  it("reads pose walk and steps", () => {
    const s = stateFromHash("#at=-6,0,3.5,10,-20&walk=1&steps=240");
    assert.deepEqual(s, {
      at: { x: -6, y: 0, z: 3.5, yaw: 10, pitch: -20 }, walk: 1, steps: 240,
      wet: 0, push: false, then: null,
    });
  });

  // A props link wets the ramp, pushes what is under the crosshair, and
  // then steps back to a second pose to watch what happened.
  it("reads wet push and then", () => {
    const s = stateFromHash("#at=3.99,0,4.4,180,-29&push=1&steps=90&wet=0.8&then=2.6,0,4.2,-140,-18");
    assert.equal(s.wet, 0.8);
    assert.equal(s.push, true);
    assert.deepEqual(s.then, { x: 2.6, y: 0, z: 4.2, yaw: -140, pitch: -18 });
    assert.equal(stateFromHash("#wet=7").wet, 1);
    assert.equal(stateFromHash("#push=yes").push, false);
  });

  // Hand-edited links cannot break the page: junk numbers fall back to the
  // start, the pitch is kept short of straight up or down, the walk stays
  // within -1..1 and the step count within one minute.
  it("clamps and repairs bad values", () => {
    const s = stateFromHash("#at=oops,1,,0,200&walk=5&steps=99999");
    assert.equal(s.at.x, START.x);
    assert.equal(s.at.y, 1);
    assert.equal(s.at.pitch, 85);
    assert.equal(s.walk, 1);
    assert.equal(s.steps, MAX_STEPS);
  });

  // Steps are whole fixed steps, and never negative.
  it("rounds steps and refuses negatives", () => {
    assert.equal(stateFromHash("#steps=10.6").steps, 11);
    assert.equal(stateFromHash("#steps=-4").steps, 0);
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the start view's link is just the page.
  it("leaves walk defaults out of the link", () => {
    assert.equal(hashFromState({}), "");
  });

  // A pose is written to two decimals, and reading it back gives it again.
  it("round-trips a pose", () => {
    const hash = hashFromState({ at: { x: 1.234, y: 0, z: -2, yaw: 45, pitch: -10 }, walk: 1, steps: 60 });
    assert.equal(hash, "#at=1.23,0,-2,45,-10&walk=1&steps=60");
    assert.deepEqual(stateFromHash(hash).at, { x: 1.23, y: 0, z: -2, yaw: 45, pitch: -10 });
  });

  // The props settings survive a round trip through the link.
  it("round-trips wet push and then", () => {
    const state = { wet: 0.5, push: true, then: { x: 1, y: 0, z: 2, yaw: 90, pitch: -10 } };
    const hash = hashFromState(state);
    assert.equal(hash, "#wet=0.5&push=1&then=1,0,2,90,-10");
    const back = stateFromHash(hash);
    assert.deepEqual([back.wet, back.push, back.then], [state.wet, state.push, state.then]);
  });
});

describe("PLACES", () => {
  // Every place on the panel has a label, a pose, and a walk short enough
  // for a link to replay. The props places just look (no steps) or walk a
  // little way into the crates.
  it("are complete replayable walks", () => {
    assert.deepEqual(PLACES.map((p) => p.id), [
      "stairs", "ramp", "steep", "wall", "ledge", "books", "crates", "slope",
    ]);
    for (const p of PLACES) {
      assert.ok(p.label.length > 0);
      assert.ok(p.steps >= 0 && p.steps <= MAX_STEPS);
      assert.ok(p.walk !== 0 || p.steps === 0, `${p.id} walks nowhere`);
      assert.deepEqual(stateFromHash(hashFromState(p)).at, p.at);
    }
  });
});
