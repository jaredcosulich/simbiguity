import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_SPEED,
  DEFAULT_WICK,
  MAX_FRAME,
  SCENES,
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlice,
  preRunSlices,
  sceneCode,
  stateFromHash,
  wickOptions,
} from "./state.js";

describe("flames wickOptions", () => {
  // The wick picker reads in percentages, one choice per allowed setting,
  // and its values are the settings the bridge takes.
  it("labels each wick setting as a percentage", () => {
    const options = wickOptions();
    assert.equal(options.length, 5);
    assert.deepEqual(options[0], { value: 0.2, label: "20 %" });
    assert.deepEqual(options.at(-1), { value: 1, label: "100 %" });
  });
});

describe("flames stateFromHash", () => {
  // An empty link opens the candle evening at half an hour a second, door
  // shut, wick at its default, live.
  it("defaults to the evening candle, live", () => {
    assert.deepEqual(stateFromHash(""), {
      scene: "evening",
      speed: 1800,
      door: false,
      wick: DEFAULT_WICK,
      t: null,
    });
  });

  // A link can name the scene, a speed from the picker, the door, a wick
  // from the picker and a moment to hold.
  it("reads every flames setting", () => {
    assert.deepEqual(stateFromHash("#scene=lamp&speed=0.1&door=open&wick=1&t=5"), {
      scene: "lamp",
      speed: 0.1,
      door: true,
      wick: 1,
      t: 5,
    });
  });

  // Unknown scenes, speeds and wicks fall back to defaults; a negative or
  // non-numeric moment is ignored; a huge one is capped at eight hours.
  it("falls back on anything it does not recognise", () => {
    const s = stateFromHash("#scene=bonfire&speed=7&wick=0.33&t=-4");
    assert.equal(s.scene, "evening");
    assert.equal(s.speed, DEFAULT_SPEED.evening);
    assert.equal(s.wick, DEFAULT_WICK);
    assert.equal(s.t, null);
    assert.equal(stateFromHash("#t=99999999").t, 8 * 3600);
  });
});

describe("flames hashFromState", () => {
  // The defaults write an empty hash, so the plain page URL stays clean.
  it("writes an empty flames hash for the defaults", () => {
    assert.equal(hashFromState(stateFromHash("")), "");
  });

  // Every non-default setting round-trips through the hash.
  it("round-trips a linked moment", () => {
    const hash = "#scene=door&speed=0.1&door=open&t=5";
    assert.equal(hashFromState(stateFromHash(hash)), hash);
  });

  // Physical camera lens=<focal35mm>,<ev100> round-trips through stateFromHash and hashFromState.
  it("lens_hash_round_trips", () => {
    const parsed = stateFromHash("#scene=evening&lens=26,5.9&t=5");
    assert.deepEqual(parsed.lens, { focal35mm: 26, ev100: 5.9 });
    const roundTripped = stateFromHash(hashFromState(parsed));
    assert.deepEqual(roundTripped, parsed);
    assert.equal(stateFromHash("#lens=0,5.9").lens, undefined);
    assert.equal(stateFromHash("#lens=abc").lens, undefined);
  });
});

describe("flames scenes", () => {
  // The bridge numbers scenes in SCENES order: evening 0, door 1, lamp 2.
  it("codes scenes in the bridge's order", () => {
    assert.deepEqual(SCENES.map(sceneCode), [0, 1, 2]);
  });

  // Choosing a scene starts it fresh at its own pace with the door shut
  // and the wick at its default, and lets go of any held moment.
  it("starts a chosen scene fresh", () => {
    const held = { scene: "evening", speed: 60, door: true, wick: 1, t: 30 };
    assert.deepEqual(chooseScene(held, "door"), {
      scene: "door",
      speed: 1,
      door: false,
      wick: DEFAULT_WICK,
      t: null,
    });
  });

  // The evening pre-runs an hour of one-second steps at a time, the
  // flicker scenes ten seconds of 5 ms steps; both within the bridge's cap.
  it("pre-runs in slices the bridge can step", () => {
    assert.equal(preRunSlice("evening"), 3600);
    assert.equal(preRunSlice("lamp"), 10);
    assert.deepEqual(preRunSlices(25, preRunSlice("door")), [10, 10, 5]);
  });

  // The shared frame clock is re-exported for the page: a live frame runs
  // real time × speed, capped at MAX_FRAME; a held moment runs nothing.
  it("re-exports the shared frame clock", () => {
    assert.equal(frameAdvance({ t: null, speed: 1 }, 1), MAX_FRAME);
    assert.equal(frameAdvance({ t: 5, speed: 1 }, 0.01), null);
  });
});
