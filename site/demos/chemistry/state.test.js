import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_SPEED,
  MAX_FRAME,
  SCENES,
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlice,
  preRunSlices,
  sceneCode,
  speedOptions,
  stateFromHash,
} from "./state.js";

const YEAR = 365.25 * 86400;

describe("stateFromHash", () => {
  // An empty link opens the letter at a minute a second, lamp on, live.
  it("defaults to the letter, live", () => {
    assert.deepEqual(stateFromHash(""), { scene: "letter", speed: 60, lamp: true, t: null });
  });

  // A link can name the scene, a speed from the picker, the lamp and a
  // moment to hold.
  it("reads every reaction-rates setting", () => {
    assert.deepEqual(stateFromHash("#scene=painting&speed=31557600&lamp=off&t=946728000"), {
      scene: "painting",
      speed: YEAR,
      lamp: false,
      t: 946728000,
    });
  });

  // Nonsense falls back to safe values: an unknown scene to the letter, a
  // speed not in the picker to the scene's default, a negative moment to
  // live, and a moment beyond two centuries is held at two centuries.
  it("refuses values a link should not carry", () => {
    assert.deepEqual(stateFromHash("#scene=moon&speed=7&t=-5"), { scene: "letter", speed: 60, lamp: true, t: null });
    assert.equal(stateFromHash("#t=1e12").t, 200 * YEAR);
  });
});

describe("hashFromState", () => {
  // Defaults are left out so the plain demo has a clean address, and every
  // setting written can be read back.
  it("writes only what differs and round-trips", () => {
    assert.equal(hashFromState(stateFromHash("")), "");
    const state = { scene: "radium", speed: YEAR, lamp: false, t: 3600 };
    assert.equal(hashFromState(state), `#scene=radium&speed=${YEAR}&lamp=off&t=3600`);
    assert.deepEqual(stateFromHash(hashFromState(state)), state);
  });
});

describe("sceneCode", () => {
  // The bridge numbers its scenes 0 letter, 1 painting, 2 radium.
  it("matches the bridge's scene numbers", () => {
    assert.deepEqual(SCENES.map(sceneCode), [0, 1, 2]);
  });
});

describe("speedOptions", () => {
  // The picker offers real time first and five years a second last.
  it("labels each speed", () => {
    const options = speedOptions();
    assert.deepEqual(options[0], { value: "1", label: "real time" });
    assert.deepEqual(options.at(-1), { value: String(5 * YEAR), label: "5 years a second" });
  });

  // Each scene's own default pace is one the picker offers.
  it("offers every scene's default speed", () => {
    const values = speedOptions().map((o) => Number(o.value));
    for (const scene of SCENES) assert.ok(values.includes(DEFAULT_SPEED[scene]), scene);
  });
});

describe("chooseScene", () => {
  // Picking a scene starts it fresh at its own pace with the lamp on, even if
  // the reader had pulled the letter away or held a moment in the last scene.
  it("starts the chosen reaction scene fresh with the lamp on", () => {
    const before = { scene: "letter", speed: 1, lamp: false, t: 600 };
    assert.deepEqual(chooseScene(before, "painting"), {
      scene: "painting",
      speed: DEFAULT_SPEED.painting,
      lamp: true,
      t: null,
    });
  });
});

describe("frameAdvance", () => {
  // A live scene runs real frame time multiplied by the speed: at a minute
  // a second a 50 ms frame is 3 simulated seconds.
  it("multiplies reaction frame time by the speed", () => {
    assert.equal(frameAdvance({ speed: 60, t: null }, 0.05), 3);
  });

  // A tab left in the background asks for a long frame; it is capped so the
  // painting does not jump decades on return.
  it("caps a long frame", () => {
    assert.equal(frameAdvance({ speed: 10, t: null }, 30), MAX_FRAME * 10);
  });

  // A held moment does not move until the reader restarts it.
  it("holds a linked reaction moment still", () => {
    assert.equal(frameAdvance({ speed: 60, t: 120 }, 0.05), null);
  });
});

describe("preRunSlices", () => {
  // A linked moment is reached in slices the bridge can step in one call:
  // an hour for the letter, ten years for the slow scenes.
  it("slices a pre-run into steppable pieces", () => {
    assert.equal(preRunSlice("letter"), 3600);
    assert.equal(preRunSlice("radium"), 10 * YEAR);
    assert.deepEqual(preRunSlices(9000, 3600), [3600, 3600, 1800]);
  });

  // No moment, or a moment of zero, means nothing to pre-run.
  it("is empty for no moment", () => {
    assert.deepEqual(preRunSlices(null, 3600), []);
    assert.deepEqual(preRunSlices(0, 3600), []);
  });
});
