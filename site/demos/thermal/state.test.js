import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_SPEED,
  MAX_FRAME,
  PRE_RUN_SLICE,
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlices,
  sceneCode,
  speedOptions,
  stateFromHash,
} from "./state.js";

describe("speedOptions", () => {
  // The picker offers real time first, then each speed-up by name.
  it("labels each heat demo speed", () => {
    const options = speedOptions();
    assert.deepEqual(options[0], { value: "1", label: "real time" });
    assert.deepEqual(options.at(-1), { value: "1800", label: "1800× faster" });
  });
});

describe("chooseScene", () => {
  // Picking a scene starts it fresh at its own pace with the heat on, even if
  // the reader had turned the heat off or held a moment in the last scene.
  it("starts the chosen scene fresh", () => {
    const before = { scene: "tea", speed: 1, heater: false, t: 600 };
    assert.deepEqual(chooseScene(before, "lamp"), { scene: "lamp", speed: DEFAULT_SPEED.lamp, heater: true, t: null });
  });
});

describe("frameAdvance", () => {
  // A live scene runs real frame time multiplied by the speed: at 60× a 50 ms
  // frame is 3 simulated seconds.
  it("multiplies frame time by the speed", () => {
    assert.equal(frameAdvance({ speed: 60, t: null }, 0.05), 3);
  });

  // A tab left in the background for a minute still only counts one capped
  // frame, so the room does not jump hours ahead.
  it("caps a long pause at one short frame", () => {
    assert.equal(frameAdvance({ speed: 10, t: null }, 60), MAX_FRAME * 10);
  });

  // A held moment from a link does not move at all.
  it("holds a linked moment still", () => {
    assert.equal(frameAdvance({ speed: 60, t: 7200 }, 0.05), null);
  });

  // Negative or non-finite frame intervals clamp to zero so WASM never sees invalid dt.
  it("clamps negative and non-finite intervals to zero", () => {
    assert.equal(frameAdvance({ speed: 60, t: null }, -0.02), 0);
    assert.equal(frameAdvance({ speed: 60, t: null }, Number.NaN), 0);
    assert.equal(frameAdvance({ speed: 60, t: null }, Number.NEGATIVE_INFINITY), 0);
  });
});

describe("stateFromHash", () => {
  // An empty hash opens the cup of tea at its own pace, heater on, running live.
  it("gives the tea defaults for an empty hash", () => {
    assert.deepEqual(stateFromHash(""), { scene: "tea", speed: 60, heater: true, t: null });
  });

  // A link can choose every setting, including a held moment two hours in.
  it("reads every heat demo setting", () => {
    assert.deepEqual(stateFromHash("#scene=room&speed=300&heater=off&t=7200"), {
      scene: "room",
      speed: 300,
      heater: false,
      t: 7200,
    });
  });

  // Unknown scenes and speeds fall back to the defaults, and the speed default
  // follows the scene: a room warms in hours, so it runs faster.
  it("falls back to defaults for unknown values", () => {
    assert.equal(stateFromHash("#scene=volcano").scene, "tea");
    assert.equal(stateFromHash("#scene=room&speed=7").speed, DEFAULT_SPEED.room);
  });

  // A held moment must be a non-negative number and is capped at two days,
  // so a link cannot make the page pre-run forever.
  it("validates and caps the held moment", () => {
    assert.equal(stateFromHash("#t=-5").t, null);
    assert.equal(stateFromHash("#t=soon").t, null);
    assert.equal(stateFromHash("#t=1e9").t, 2 * 24 * 3600);
  });
});

describe("hashFromState", () => {
  // Default settings write no hash at all, so the plain page URL stays clean.
  it("writes no hash for the tea defaults", () => {
    assert.equal(hashFromState({ scene: "tea", speed: 60, heater: true, t: null }), "");
  });

  // Anything that differs from the defaults survives a round trip.
  it("round-trips a lamp moment through the hash", () => {
    const state = { scene: "lamp", speed: 1, heater: false, t: 90 };
    assert.deepEqual(stateFromHash(hashFromState(state)), state);
  });
});

describe("sceneCode", () => {
  // The bridge numbers its scenes tea 0, room 1, lamp 2 (`thermal_new`).
  it("matches the bridge's numbering", () => {
    assert.deepEqual(["tea", "room", "lamp"].map(sceneCode), [0, 1, 2]);
  });
});

describe("preRunSlices", () => {
  // 1500 s of pre-run goes as two full slices and the 300 s remainder.
  it("splits a pre-run into bridge-sized slices", () => {
    assert.deepEqual(preRunSlices(1500), [PRE_RUN_SLICE, PRE_RUN_SLICE, 300]);
  });

  // A live (null) or zero moment needs no pre-run at all.
  it("is empty for no held moment", () => {
    assert.deepEqual(preRunSlices(null), []);
    assert.deepEqual(preRunSlices(0), []);
  });

  // The slices always add back up to the moment asked for.
  it("sums to the requested time", () => {
    const sum = preRunSlices(7250, 1000).reduce((a, b) => a + b, 0);
    assert.equal(sum, 7250);
  });
});
