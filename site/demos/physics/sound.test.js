import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  IMPACT_KIND,
  MAX_VOICES_PER_FRAME,
  createPhysicsSoundController,
  panForImpact,
  selectLoudestImpacts,
} from "./sound.js";

function makeFakes() {
  let fetchCount = 0;
  let contextCount = 0;
  let resumeCount = 0;
  let suspendCount = 0;
  const strikeCalls = [];
  const playCalls = [];

  const loadAudio = async (url) => {
    fetchCount++;
    return {
      acoustics: {
        sampleRate: () => 44100,
        contactStrike: (...args) => {
          strikeCalls.push([String(url), ...args]);
          return new Float32Array([0.1, -0.1]);
        },
      },
    };
  };

  const makeContext = () => {
    contextCount++;
    return {
      currentTime: 10.0,
      resume: async () => { resumeCount++; },
      suspend: async () => { suspendCount++; },
    };
  };

  const makeMixer = (_ctx, _sr) => ({
    play: (samples, opts) => {
      playCalls.push({ samples, opts });
    },
  });

  return {
    loadAudio,
    makeContext,
    makeMixer,
    strikeCalls,
    playCalls,
    counts: () => ({ fetchCount, contextCount, resumeCount, suspendCount }),
  };
}

describe("panForImpact", () => {
  // Maps cradle x coordinates across the stereo field and clamps outside bounds.
  it("maps cradle x positions from left to right and clamps extremes", () => {
    assert.equal(panForImpact(0.4, "cradle"), 0);
    assert.ok(panForImpact(0.0, "cradle") < -0.5);
    assert.ok(panForImpact(0.8, "cradle") > 0.5);
    assert.equal(panForImpact(-10, "cradle"), -1);
    assert.equal(panForImpact(10, "cradle"), 1);
  });

  // Maps ball_pit and default preset x coordinates and returns 0 for non-finite inputs.
  it("handles ball_pit default span and non-finite coordinates", () => {
    assert.equal(panForImpact(0, "ball_pit"), 0);
    assert.equal(panForImpact(9, "ball_pit"), 1);
    assert.equal(panForImpact(-9, "ball_pit"), -1);
    assert.equal(panForImpact(2.5, "other"), 0.5);
    assert.equal(panForImpact(Number.NaN, "cradle"), 0);
    assert.equal(panForImpact(Number.POSITIVE_INFINITY, "ball_pit"), 0);
  });
});

describe("selectLoudestImpacts", () => {
  // Orders impacts by descending impulse and caps the list at maxVoices.
  it("picks the loudest impacts up to the voice cap", () => {
    const many = Array.from({ length: 20 }, (_, i) => ({
      impulse: (i + 1) * 0.25,
      speed: 1.0,
      x: 0,
      y: 0,
      kind: IMPACT_KIND.BALL_FLOOR,
    }));
    const picked = selectLoudestImpacts(many);
    assert.equal(picked.length, MAX_VOICES_PER_FRAME);
    assert.equal(picked[0].impulse, 5.0);
    assert.equal(picked[picked.length - 1].impulse, 3.25);
    for (let i = 1; i < picked.length; i++) {
      assert.ok(picked[i - 1].impulse >= picked[i].impulse);
    }
  });

  // Filters invalid zero negative and non-finite impacts and handles empty input.
  it("ignores invalid zero negative or non-finite entries", () => {
    assert.deepEqual(selectLoudestImpacts([]), []);
    assert.deepEqual(selectLoudestImpacts(null), []);
    const mixed = [
      null,
      { impulse: 0, speed: 1 },
      { impulse: -2, speed: 1 },
      { impulse: 1, speed: 0 },
      { impulse: Number.NaN, speed: 1 },
      { impulse: 2, speed: Number.POSITIVE_INFINITY },
      { impulse: 1.5, speed: 2.0, x: 0, y: 0, kind: IMPACT_KIND.BALL_BALL },
    ];
    const picked = selectLoudestImpacts(mixed, 4);
    assert.equal(picked.length, 1);
    assert.equal(picked[0].impulse, 1.5);
    assert.deepEqual(selectLoudestImpacts(mixed, 0), []);
  });
});

describe("createPhysicsSoundController", () => {
  // Never fetches audio wasm or opens an AudioContext before toggle and ignores impacts while off.
  it("stays lazy and silent before toggle is called", () => {
    const fakes = makeFakes();
    const ctrl = createPhysicsSoundController({
      loadAudio: fakes.loadAudio,
      audioWasmUrl: "fake://audio.wasm",
      makeContext: fakes.makeContext,
      makeMixer: fakes.makeMixer,
    });
    assert.equal(ctrl.isEnabled(), false);
    const played = ctrl.onImpacts(
      [{ impulse: 2.0, speed: 3.0, x: 0.2, y: 0.0, kind: IMPACT_KIND.BALL_BALL }],
      "cradle",
    );
    assert.equal(played, 0);
    assert.deepEqual(fakes.counts(), {
      fetchCount: 0,
      contextCount: 0,
      resumeCount: 0,
      suspendCount: 0,
    });
    assert.equal(fakes.playCalls.length, 0);
  });

  // Loads audio once on first toggle, caps at 8 loudest voices per frame, pans by x, and stops when toggled off.
  it("caps at 8 loudest voices per frame routes materials and stops when toggled off", async () => {
    const fakes = makeFakes();
    const ctrl = createPhysicsSoundController({
      loadAudio: fakes.loadAudio,
      audioWasmUrl: "fake://audio.wasm",
      makeContext: fakes.makeContext,
      makeMixer: fakes.makeMixer,
    });

    assert.equal(await ctrl.toggle(), true);
    assert.equal(ctrl.isEnabled(), true);
    assert.equal(fakes.counts().fetchCount, 1);
    assert.equal(fakes.counts().contextCount, 1);

    const impacts = Array.from({ length: 12 }, (_, i) => ({
      impulse: i + 1,
      speed: 0.5 + i * 0.2,
      x: i % 2 === 0 ? -4.5 : 4.5,
      y: 0,
      kind: i % 2 === 0 ? IMPACT_KIND.BALL_BALL : IMPACT_KIND.BALL_FLOOR,
    }));
    const played = ctrl.onImpacts(impacts, "ball_pit");
    assert.equal(played, 8);
    assert.equal(fakes.playCalls.length, 8);
    assert.equal(ctrl.stats().voicesPlayed, 8);

    // Loudest entry (index 11, impulse 12, odd -> BALL_FLOOR) plays first as steel on oak.
    assert.deepEqual(fakes.strikeCalls[0].slice(1), ["steel", "oak", 1.0, 0.1, 0.5 + 11 * 0.2]);
    assert.equal(fakes.playCalls[0].opts.gain, 1);
    assert.equal(fakes.playCalls[0].opts.pan, 0.5);

    // Second loudest (index 10, impulse 11, even -> BALL_BALL) plays as steel on steel with half effective mass.
    assert.deepEqual(fakes.strikeCalls[1].slice(1), ["steel", "steel", 0.5, 0.1, 0.5 + 10 * 0.2]);
    assert.equal(fakes.playCalls[1].opts.pan, -0.5);

    // Toggling off suspends context and silences further impacts; re-enabling does not re-fetch wasm.
    assert.equal(await ctrl.toggle(), false);
    assert.equal(fakes.counts().suspendCount, 1);
    assert.equal(ctrl.onImpacts(impacts, "ball_pit"), 0);
    assert.equal(await ctrl.toggle(), true);
    assert.equal(fakes.counts().fetchCount, 1);
  });
});
