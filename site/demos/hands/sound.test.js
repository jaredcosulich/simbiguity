import { describe, it, before, after } from "node:test";
import assert from "node:assert/strict";

import {
  BOX_HALF_TRAVEL_CM,
  GRAIN_SEED,
  MAX_TILT_DEG,
  ROLL_REARM_SECONDS,
  ROLL_SPEED_CM_S,
  clampTiltDeg,
  createHandsSoundController,
  panFromMarble,
} from "./sound.js";

/** Minimal WebAudio stand-ins capturing every played node and stereo pan. */
function fakeWebAudio() {
  const plays = [];
  let current = null;
  const node = (kind, opts = {}) => {
    const n = { kind, opts, connect(next) { return next; } };
    if (current) current.nodes.push(n);
    return n;
  };
  const globals = {
    GainNode: function (c, o) { return node("gain", o); },
    BiquadFilterNode: function (c, o) { return node("lowpass", o); },
    StereoPannerNode: function (c, o) {
      if (current) current.pan = o.pan;
      return node("pan", o);
    },
    ConvolverNode: function (c, o) { return node("convolver", o); },
  };
  const ctx = {
    sampleRate: 48000,
    resumed: 0,
    destination: { kind: "destination" },
    resume() { this.resumed += 1; return Promise.resolve(); },
    createBuffer: (channels, length, rate) => ({
      channels,
      length,
      rate,
      data: null,
      copyToChannel(s) { this.data = s; },
    }),
    createBufferSource() {
      current = { samples: null, pan: null, started: false, nodes: [] };
      const play = current;
      plays.push(play);
      return {
        set buffer(b) { play.samples = b.data; },
        connect(next) { return next; },
        start() { play.started = true; },
      };
    },
  };
  return { ctx, plays, globals };
}

/** Fake acoustics bridge recording roll and latch synthesis calls. */
function fakeAcoustics() {
  const rolls = [];
  let latches = 0;
  return {
    rolls,
    get latches() { return latches; },
    sampleRate: () => 44100,
    contactRoll(tiltDeg, seed) {
      rolls.push({ tiltDeg, seed });
      return { samples: new Float32Array([0.1, 0.2, 0.3]), endX: 0.1 };
    },
    contactLatch() {
      latches += 1;
      return new Float32Array([0.5, -0.5]);
    },
  };
}

describe("clampTiltDeg", () => {
  // Valid tilt angles inside the contactRoll domain pass through unchanged.
  it("keeps angles within the allowed range", () => {
    assert.equal(clampTiltDeg(0), 0);
    assert.equal(clampTiltDeg(15), 15);
    assert.equal(clampTiltDeg(-22.5), -22.5);
  });

  // Angles steeper than the contactRoll limit are clamped to plus or minus 45 degrees.
  it("clamps steep angles to plus or minus 45 degrees", () => {
    assert.equal(clampTiltDeg(90), MAX_TILT_DEG);
    assert.equal(clampTiltDeg(-120), -MAX_TILT_DEG);
  });

  // Non-finite or missing inputs default safely to level.
  it("defaults non-finite values to zero", () => {
    assert.equal(clampTiltDeg(NaN), 0);
    assert.equal(clampTiltDeg(Infinity), 0);
    assert.equal(clampTiltDeg(undefined), 0);
  });
});

describe("panFromMarble", () => {
  // A centred marble pans to the middle; left and right positions pan proportionally.
  it("maps marble position along the box to stereo pan", () => {
    assert.equal(panFromMarble(0), 0);
    assert.ok(Math.abs(panFromMarble(BOX_HALF_TRAVEL_CM / 2) - 0.5) < 1e-12);
    assert.ok(Math.abs(panFromMarble(-BOX_HALF_TRAVEL_CM / 2) + 0.5) < 1e-12);
  });

  // Positions beyond either end of the box clamp to full left or full right.
  it("clamps marble positions past either end to full stereo pan", () => {
    assert.equal(panFromMarble(-25), -1);
    assert.equal(panFromMarble(25), 1);
  });

  // Non-finite inputs pan to centre.
  it("defaults non-finite positions to centre", () => {
    assert.equal(panFromMarble(NaN), 0);
    assert.equal(panFromMarble(undefined), 0);
  });
});

describe("createHandsSoundController", () => {
  const web = fakeWebAudio();
  before(() => Object.assign(globalThis, web.globals));
  after(() => { for (const k of Object.keys(web.globals)) delete globalThis[k]; });

  function makeHarness(initialReadouts = {}) {
    web.plays.length = 0;
    web.ctx.resumed = 0;
    const acoustics = fakeAcoustics();
    let loads = 0;
    let state = { time: 0, marble: 0, pin: -10, boxTilt: 0, marbleSpeed: 0, ...initialReadouts };
    const controller = createHandsSoundController({
      getReadouts: () => state,
      loadAudio: async () => {
        loads += 1;
        return { acoustics };
      },
      makeContext: () => web.ctx,
    });
    return {
      controller,
      acoustics,
      get loads() { return loads; },
      setState(patch) { state = { ...state, ...patch }; },
    };
  }

  // Creating the controller and stepping frames while Sound is off fetches no audio WASM and plays nothing.
  it("fetches no audio bridge and plays nothing while sound is off", () => {
    const h = makeHarness({ boxTilt: 15, marble: -8, marbleSpeed: 12, pin: 25 });
    h.controller.frame(1 / 60);
    h.controller.frame(1 / 60);
    assert.equal(h.loads, 0);
    assert.equal(h.acoustics.rolls.length, 0);
    assert.equal(h.acoustics.latches, 0);
    assert.equal(web.plays.length, 0);
    assert.equal(h.controller.isEnabled(), false);
  });

  // Over a 3 second continuous tilt the roll plays exactly once, not once per frame.
  it("plays_one_roll_per_roll", async () => {
    const h = makeHarness({ time: 0, boxTilt: 15, marble: -6, marbleSpeed: 0 });
    assert.equal(await h.controller.toggle(), true);
    assert.equal(h.loads, 1);

    const dt = 1 / 60;
    for (let i = 1; i <= 180; i++) {
      h.setState({ time: i * dt, boxTilt: 15, marble: -6 - i * 0.03, marbleSpeed: 8 });
      h.controller.frame();
    }

    assert.equal(h.acoustics.rolls.length, 1);
    assert.equal(h.acoustics.rolls[0].tiltDeg, 15);
    assert.equal(h.acoustics.rolls[0].seed, GRAIN_SEED);
    assert.equal(web.plays.length, 1);
    assert.equal(web.plays[0].started, true);
  });

  // Brief stillness under 0.5 seconds does not re-arm; resting 0.5 seconds re-arms a new roll.
  it("re-arms only after the marble rests for half a second", async () => {
    const h = makeHarness({ time: 0, boxTilt: 15, marble: -5, marbleSpeed: 5 });
    await h.controller.toggle();
    h.controller.frame(0.1);
    assert.equal(h.acoustics.rolls.length, 1);

    // Rest briefly (0.3 s < 0.5 s) and roll again: must not trigger a second roll.
    h.setState({ marbleSpeed: 0 });
    h.controller.frame(0.3);
    h.setState({ marbleSpeed: 4 });
    h.controller.frame(0.1);
    assert.equal(h.acoustics.rolls.length, 1);

    // Rest for the full re-arm window (0.5 s) and roll the other way: triggers a second roll.
    h.setState({ marbleSpeed: 0 });
    h.controller.frame(0.25);
    h.controller.frame(ROLL_REARM_SECONDS - 0.25);
    h.setState({ boxTilt: -15, marble: 6, marbleSpeed: ROLL_SPEED_CM_S + 2 });
    h.controller.frame(0.05);
    assert.equal(h.acoustics.rolls.length, 2);
    assert.equal(h.acoustics.rolls[1].tiltDeg, -15);
  });

  // Extreme tilt angles clamp to 45 degrees and pan tracks the marble position on either side.
  it("clamps tilt to 45 degrees and pans from the marble position", async () => {
    const h = makeHarness({ time: 0, boxTilt: 72, marble: -BOX_HALF_TRAVEL_CM, marbleSpeed: 10 });
    await h.controller.toggle();
    h.controller.frame(0.02);
    assert.equal(h.acoustics.rolls[0].tiltDeg, 45);
    assert.equal(web.plays[0].pan, -1);
    assert.equal(web.plays[0].nodes.filter((n) => n.kind === "convolver").length, 0);

    // Rest and tilt the opposite way: roll clamps to -45 and pans right.
    h.setState({ marbleSpeed: 0 });
    h.controller.frame(ROLL_REARM_SECONDS);
    h.setState({ boxTilt: -80, marble: BOX_HALF_TRAVEL_CM / 2, marbleSpeed: 9 });
    h.controller.frame(0.02);
    assert.equal(h.acoustics.rolls[1].tiltDeg, -45);
    assert.ok(Math.abs(web.plays[1].pan - 0.5) < 1e-12);
  });

  // Pushing the pin home plays one latch click and only clicks again after leaving and re-seating.
  it("plays one click per pin seating", async () => {
    const h = makeHarness({ pin: -15 });
    await h.controller.toggle();
    h.controller.frame(0.02);
    assert.equal(h.acoustics.latches, 0);

    h.setState({ pin: 12 });
    h.controller.frame(0.02);
    h.setState({ pin: 33 });
    h.controller.frame(0.02);
    assert.equal(h.acoustics.latches, 1);
    assert.equal(web.plays[0].pan, 0);

    h.setState({ pin: -2 });
    h.controller.frame(0.02);
    h.setState({ pin: 8 });
    h.controller.frame(0.02);
    assert.equal(h.acoustics.latches, 2);
  });

  // Turning Sound off silences frames, and turning it back on reuses the loaded bridge without refetching.
  it("silences frames when toggled off and reuses the loaded bridge", async () => {
    const h = makeHarness({ boxTilt: 15, marble: -4, marbleSpeed: 6, pin: -5 });
    assert.equal(await h.controller.toggle(), true);
    assert.equal(await h.controller.toggle(), false);
    h.controller.frame(0.02);
    h.setState({ pin: 20 });
    h.controller.frame(0.02);
    assert.equal(h.acoustics.rolls.length, 0);
    assert.equal(h.acoustics.latches, 0);

    assert.equal(await h.controller.toggle(), true);
    h.controller.frame(0.02);
    assert.equal(h.loads, 1);
    assert.equal(h.acoustics.rolls.length, 1);
    assert.equal(h.acoustics.latches, 1);
  });

  // Jumping backwards in simulation time on a preset reset re-arms roll and pin triggers.
  it("re-arms triggers when a preset restarts simulation time", async () => {
    const h = makeHarness({ time: 2.0, boxTilt: 15, marble: -6, marbleSpeed: 5, pin: 20 });
    await h.controller.toggle();
    h.controller.frame();
    assert.equal(h.acoustics.rolls.length, 1);
    assert.equal(h.acoustics.latches, 1);

    // Preset restarts at an earlier time with fresh motion.
    h.setState({ time: 0.5, boxTilt: 15, marble: -6, marbleSpeed: 5, pin: 20 });
    h.controller.frame();
    assert.equal(h.acoustics.rolls.length, 2);
    assert.equal(h.acoustics.latches, 2);
  });
});
