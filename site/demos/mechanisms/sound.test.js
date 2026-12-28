import { describe, it, before, after } from "node:test";
import assert from "node:assert/strict";

import { burstSpacing, createMechanismsSoundController } from "./sound.js";

function fakeWebAudio(initialTime = 1.0) {
  const plays = [];
  let contextsMade = 0;
  let resumed = 0;
  let suspended = 0;
  let now = initialTime;

  const node = (kind, opts = {}) => ({
    kind,
    opts,
    connect(next) { return next; },
  });

  const globals = {
    GainNode: function (c, o) { return node("gain", o); },
    BiquadFilterNode: function (c, o) { return node("lowpass", o); },
    StereoPannerNode: function (c, o) { return node("pan", o); },
    ConvolverNode: function (c, o) { return node("convolver", o); },
  };

  function makeContext() {
    contextsMade += 1;
    return {
      sampleRate: 48000,
      get currentTime() { return now; },
      destination: { kind: "destination" },
      resume: () => { resumed += 1; return Promise.resolve(); },
      suspend: () => { suspended += 1; return Promise.resolve(); },
      createBuffer: (channels, length, rate) => ({
        channels,
        length,
        rate,
        data: null,
        copyToChannel(s) { this.data = s; },
      }),
      createBufferSource() {
        const src = {
          buffer: null,
          connect(next) { return next; },
          start(when) {
            plays.push({ samples: src.buffer.data, when });
          },
        };
        return src;
      },
    };
  }

  return {
    globals,
    makeContext,
    plays,
    advanceTime: (dt) => { now += dt; },
    counts: () => ({ contextsMade, resumed, suspended }),
  };
}

describe("burstSpacing", () => {
  // A single event needs no spacing between strikes.
  it("returns zero for one or fewer events", () => {
    assert.equal(burstSpacing(1, 0.016, 1.0, 0.05), 0);
    assert.equal(burstSpacing(0, 0.016, 1.0, 0.05), 0);
  });

  // Multiple events fit inside dt using the smaller of preferredInterval and dt divided by count.
  it("clamps preferred spacing to the frame duration divided by count", () => {
    assert.equal(burstSpacing(4, 0.2, 1.0, 0.05), 0.05);
    assert.equal(burstSpacing(2, 2.0, 0.4, 0.05), 0.4);
  });

  // Missing or zero dt and preferredInterval fall back cleanly to fallbackSpacing.
  it("falls back when frame dt or preferred interval is absent", () => {
    assert.equal(burstSpacing(3, 0.09, 0, 0.05), 0.03);
    assert.equal(burstSpacing(3, 0, 0.2, 0.05), 0.2);
    assert.equal(burstSpacing(3, 0, 0, 0.05), 0.05);
  });
});

describe("createMechanismsSoundController", () => {
  const tickSamples = new Float32Array([0.8, -0.4, 0.2]);
  const latchSamples = new Float32Array([0.3, -0.1, 0.05]);
  let audio;

  before(() => {
    audio = fakeWebAudio();
    Object.assign(globalThis, audio.globals);
  });

  after(() => {
    for (const k of Object.keys(audio.globals)) delete globalThis[k];
  });

  function makeController({ readoutsRef, pausedRef, loadFn } = {}) {
    let loads = 0;
    const defaultLoad = async () => {
      loads += 1;
      return {
        acoustics: {
          contactTick: () => tickSamples,
          contactLatch: () => latchSamples,
          sampleRate: () => 44100,
        },
      };
    };
    const controller = createMechanismsSoundController({
      getReadouts: () => readoutsRef.current,
      isPaused: () => pausedRef.current,
      loadAudio: loadFn ?? defaultLoad,
      makeContext: audio.makeContext,
    });
    return { controller, getLoads: () => loads };
  }

  // No audio WASM fetch or AudioContext construction happens before the first user toggle.
  it("does not fetch audio wasm or construct AudioContext before toggle", () => {
    audio.plays.length = 0;
    const beforeCtx = audio.counts().contextsMade;
    const readoutsRef = { current: { clockTicks: 0, clockInterval: 1.0, ratchetClicks: 0 } };
    const pausedRef = { current: false };
    const { controller, getLoads } = makeController({ readoutsRef, pausedRef });

    readoutsRef.current = { clockTicks: 5, clockInterval: 1.0, ratchetClicks: 2 };
    const played = controller.frame(0.016);

    assert.deepEqual(played, { ticks: 0, clicks: 0 });
    assert.equal(getLoads(), 0);
    assert.equal(audio.counts().contextsMade, beforeCtx);
    assert.equal(audio.plays.length, 0);
    assert.equal(controller.isEnabled(), false);
  });

  // Target acceptance test: fifteen counted simulation ticks trigger exactly fifteen played ticks.
  it("plays_one_tick_per_counted_tick", async () => {
    audio.plays.length = 0;
    const readoutsRef = { current: { clockTicks: 0, clockInterval: 1.0, ratchetClicks: 0 } };
    const pausedRef = { current: false };
    const { controller } = makeController({ readoutsRef, pausedRef });

    assert.equal(await controller.toggle(), true);
    for (let i = 1; i <= 15; i += 1) {
      audio.advanceTime(1.0);
      readoutsRef.current = { clockTicks: i, clockInterval: 1.0, ratchetClicks: 0 };
      const res = controller.frame(1.0);
      assert.deepEqual(res, { ticks: 1, clicks: 0 });
    }

    assert.equal(controller.stats().ticksPlayed, 15);
    assert.equal(controller.stats().clicksPlayed, 0);
    assert.equal(audio.plays.length, 15);
    assert.ok(audio.plays.every((p) => p.samples === tickSamples));
  });

  // When a single frame advances by several ticks, all n ticks are spread across WebAudio timestamps.
  it("spreads multi-tick bursts across the frame using WebAudio timestamps", async () => {
    audio.plays.length = 0;
    const readoutsRef = { current: { clockTicks: 2, clockInterval: 1.0, ratchetClicks: 0 } };
    const pausedRef = { current: false };
    const { controller } = makeController({ readoutsRef, pausedRef });

    await controller.toggle();
    readoutsRef.current = { clockTicks: 6, clockInterval: 1.0, ratchetClicks: 0 };
    const res = controller.frame(0.2);

    assert.deepEqual(res, { ticks: 4, clicks: 0 });
    assert.equal(audio.plays.length, 4);
    const times = audio.plays.map((p) => p.when);
    assert.ok(times.every((t) => Number.isFinite(t)));
    for (let i = 1; i < times.length; i += 1) {
      assert.ok(Math.abs((times[i] - times[i - 1]) - 0.05) < 1e-9);
    }
  });

  // Paused frames and disabled sound stay silent, and unpausing does not replay missed counts.
  it("stays silent while paused or off and skips missed counts", async () => {
    audio.plays.length = 0;
    const readoutsRef = { current: { clockTicks: 1, clockInterval: 1.0, ratchetClicks: 0 } };
    const pausedRef = { current: true };
    const { controller } = makeController({ readoutsRef, pausedRef });

    await controller.toggle();
    readoutsRef.current = { clockTicks: 4, clockInterval: 1.0, ratchetClicks: 3 };
    assert.deepEqual(controller.frame(0.05), { ticks: 0, clicks: 0 });
    assert.equal(audio.plays.length, 0);

    pausedRef.current = false;
    assert.deepEqual(controller.frame(0.05), { ticks: 0, clicks: 0 });
    assert.equal(audio.plays.length, 0);

    assert.equal(await controller.toggle(), false);
    readoutsRef.current = { clockTicks: 8, clockInterval: 1.0, ratchetClicks: 5 };
    assert.deepEqual(controller.frame(0.05), { ticks: 0, clicks: 0 });
    assert.equal(audio.plays.length, 0);
  });

  // Counted ratchet clicks trigger latch sound samples and track click statistics separately.
  it("plays latch samples for each counted ratchet click", async () => {
    audio.plays.length = 0;
    const readoutsRef = { current: { clockTicks: 0, clockInterval: 1.0, ratchetClicks: 1 } };
    const pausedRef = { current: false };
    const { controller } = makeController({ readoutsRef, pausedRef });

    await controller.toggle();
    readoutsRef.current = { clockTicks: 0, clockInterval: 1.0, ratchetClicks: 4 };
    const res = controller.frame(0.06);

    assert.deepEqual(res, { ticks: 0, clicks: 3 });
    assert.equal(controller.stats().clicksPlayed, 3);
    assert.equal(audio.plays.length, 3);
    assert.ok(audio.plays.every((p) => p.samples === latchSamples));
  });

  // Re-baselining via sync prevents preset jumps from replaying historical tick or click counts.
  it("re-baselines counters on sync after a preset jump", async () => {
    audio.plays.length = 0;
    const readoutsRef = { current: { clockTicks: 0, clockInterval: 1.0, ratchetClicks: 0 } };
    const pausedRef = { current: false };
    const { controller } = makeController({ readoutsRef, pausedRef });

    await controller.toggle();
    const presetReadouts = { clockTicks: 12, clockInterval: 1.0, ratchetClicks: 7 };
    readoutsRef.current = presetReadouts;
    controller.sync(presetReadouts);

    assert.deepEqual(controller.frame(0.016), { ticks: 0, clicks: 0 });
    assert.equal(audio.plays.length, 0);
  });

  // A failed audio load keeps sound off and allows a subsequent toggle to retry cleanly.
  it("clears failed load state so a later toggle can succeed", async () => {
    audio.plays.length = 0;
    let attempt = 0;
    const readoutsRef = { current: { clockTicks: 0, clockInterval: 1.0, ratchetClicks: 0 } };
    const pausedRef = { current: false };
    const { controller } = makeController({
      readoutsRef,
      pausedRef,
      loadFn: async () => {
        attempt += 1;
        if (attempt === 1) throw new Error("network down");
        return {
          acoustics: {
            contactTick: () => tickSamples,
            contactLatch: () => latchSamples,
            sampleRate: () => 44100,
          },
        };
      },
    });

    await assert.rejects(() => controller.toggle(), /network down/);
    assert.equal(controller.isEnabled(), false);
    assert.equal(await controller.toggle(), true);
    assert.equal(controller.isEnabled(), true);
  });
});
