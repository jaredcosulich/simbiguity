import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  MAX_FRAME as sharedMaxFrame,
  frameAdvance as sharedFrameAdvance,
  preRunSlices as sharedPreRunSlices,
} from "../../js/demo-clock.js";
import {
  DEFAULT_SPEED,
  FIN_DEFAULTS,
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

  // Picking the cooling fin attaches fresh default fin parameters.
  it("attaches default fin parameters when choosing the cooling fin", () => {
    const before = { scene: "tea", speed: 60, heater: true, t: null };
    assert.deepEqual(chooseScene(before, "fin"), {
      scene: "fin",
      speed: DEFAULT_SPEED.fin,
      heater: true,
      t: null,
      fin: { ...FIN_DEFAULTS },
    });
  });
});

describe("frameAdvance", () => {
  // The heat demo re-exports the shared demo clock instead of keeping its own
  // copy, so fixes to frame clamping or held moments apply here too.
  it("re-exports the shared frame clock", () => {
    assert.strictEqual(MAX_FRAME, sharedMaxFrame);
    assert.strictEqual(frameAdvance, sharedFrameAdvance);
    assert.strictEqual(preRunSlices, sharedPreRunSlices);
    assert.equal(frameAdvance({ speed: 60, t: null }, 1), MAX_FRAME * 60);
    assert.equal(frameAdvance({ speed: 60, t: 7200 }, 0.05), null);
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

  // The cooling fin parses length, convection, material preset and clamped bounds.
  it("parses and clamps cooling fin parameters from the hash", () => {
    assert.deepEqual(stateFromHash("#scene=fin").fin, FIN_DEFAULTS);
    assert.deepEqual(stateFromHash("#scene=fin&length=1000&h=50&mat=steel").fin, {
      lengthMm: 1000,
      convection: 50,
      conductivity: 16,
    });
    assert.deepEqual(stateFromHash("#scene=fin&length=5&h=999&k=0").fin, {
      lengthMm: 20,
      convection: 100,
      conductivity: 5,
    });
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

  // Default cooling fin omits fin query params while custom fin settings round-trip.
  it("round-trips cooling fin parameters and omits default fin values", () => {
    const defFin = { scene: "fin", speed: DEFAULT_SPEED.fin, heater: true, t: null, fin: { ...FIN_DEFAULTS } };
    assert.equal(hashFromState(defFin), "#scene=fin");
    const custom = {
      scene: "fin",
      speed: DEFAULT_SPEED.fin,
      heater: true,
      t: null,
      fin: { lengthMm: 1000, convection: 40, conductivity: 16 },
    };
    assert.equal(hashFromState(custom), "#scene=fin&length=1000&h=40&k=16");
    assert.deepEqual(stateFromHash(hashFromState(custom)), custom);
  });
});

describe("sceneCode", () => {
  // The bridge numbers its scenes tea 0, room 1, lamp 2, fin 3.
  it("matches the bridge's numbering", () => {
    assert.deepEqual(["tea", "room", "lamp", "fin"].map(sceneCode), [0, 1, 2, 3]);
  });
});

describe("preRunSlices", () => {
  // 1500 s of pre-run goes as two 600 s heat-bridge slices and the 300 s remainder.
  it("splits a pre-run into bridge-sized slices", () => {
    assert.equal(PRE_RUN_SLICE, 600);
    assert.deepEqual(preRunSlices(1500, PRE_RUN_SLICE), [600, 600, 300]);
  });
});
