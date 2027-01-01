import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CLOCK_POLL_MS,
  playDropImpacts,
  startPendulumClockLoop,
} from "./sound-schedule.js";

const HEARD = { room: 3, broadbandDb: 22, direct: 0.3, pan: 0, cutoffHz: 800 };

/** Builds a fake mixer and audio bridge recording drop impact synthesis and playback. */
function makeDropFixture({ currentTime = 10.0, withImpactImpulse = true } = {}) {
  const played = [];
  const calls = [];
  const mixer = {
    ctx: currentTime === null ? {} : { currentTime },
    play: (samples, opts) => played.push({ samples, opts }),
  };
  const audio = {
    impact: (room, mass, height) => {
      calls.push(["impact", room, mass, height]);
      return new Float32Array([0.5]);
    },
  };
  if (withImpactImpulse) {
    audio.impactImpulse = (room, mass, impulse) => {
      calls.push(["impactImpulse", room, mass, impulse]);
      return new Float32Array([impulse]);
    };
  }
  return { mixer, audio, played, calls };
}

/** Builds a fake pendulum clock and interval scheduler for loop tests. */
function makeClockFixture(tickSteps) {
  let steps = 0;
  let lastDt = 0;
  const ticks = [];
  const timers = [];
  const clock = {
    step: (dt) => {
      steps += 1;
      lastDt = dt;
      const deltaTicks = tickSteps.includes(steps) ? 1 : 0;
      const totalTicks = ticks.length + deltaTicks;
      return { deltaTicks, totalTicks, intervalS: 1.0, lengthM: 0.994 };
    },
  };
  const every = (fn, ms) => {
    timers.push([fn, ms]);
    return 42;
  };
  return { clock, every, ticks, timers, stepCount: () => steps, lastDt: () => lastDt };
}

describe("playDropImpacts", () => {
  // Schedules every rigid-body impact through impactImpulse at its relative bounce offset.
  it("schedules each rigid-body impact with relative timing offsets", () => {
    const env = makeDropFixture({ currentTime: 10.0, withImpactImpulse: true });
    const count = playDropImpacts(env.mixer, env.audio, HEARD, {
      massKg: 1.5,
      events: [
        { time: 0.4, impulse: 5.2 },
        { time: 0.9, impulse: 2.1 },
      ],
    });
    assert.equal(count, 2);
    assert.deepEqual(env.calls, [["impactImpulse", 3, 1.5, 5.2], ["impactImpulse", 3, 1.5, 2.1]]);
    assert.equal(env.played[0].opts.when, undefined);
    assert.ok(Math.abs(env.played[1].opts.when - 10.5) < 1e-9);
    assert.equal(env.played[1].opts.room, 3);
  });

  // Falls back to the built-in 1 kg / 1 m floor impact when dropResult is null or empty.
  it("falls back to default impact when dropResult has no events", () => {
    const env = makeDropFixture({ currentTime: 2.0, withImpactImpulse: true });
    assert.equal(playDropImpacts(env.mixer, env.audio, HEARD, null), 1);
    assert.equal(playDropImpacts(env.mixer, env.audio, HEARD, { events: [] }), 1);
    assert.deepEqual(env.calls, [["impact", 3, 1, 1], ["impact", 3, 1, 1]]);
    assert.equal(env.played.length, 2);
  });

  // Falls back to impact when the bridge does not expose impactImpulse.
  it("falls back to impact when bridge lacks impactImpulse", () => {
    const env = makeDropFixture({ currentTime: null, withImpactImpulse: false });
    assert.equal(playDropImpacts(env.mixer, env.audio, HEARD, { events: [{ time: 0.1, impulse: 3 }] }), 1);
    assert.deepEqual(env.calls, [["impact", 3, 1, 1]]);
  });
});

describe("startPendulumClockLoop", () => {
  // Primes until the first escapement beat fires, then schedules periodic stepping at CLOCK_POLL_MS.
  it("primes to the first beat and polls at CLOCK_POLL_MS", () => {
    const env = makeClockFixture([3, 5]);
    const handle = startPendulumClockLoop({
      clock: env.clock,
      every: env.every,
      onTick: (st) => env.ticks.push(st.totalTicks),
    });
    assert.equal(handle, 42);
    assert.equal(env.stepCount(), 3);
    assert.equal(env.lastDt(), CLOCK_POLL_MS / 1000);
    assert.deepEqual(env.ticks, [1]);
    assert.equal(env.timers[0][1], CLOCK_POLL_MS);

    env.timers[0][0]();
    assert.deepEqual(env.ticks, [1]);
    env.timers[0][0]();
    assert.deepEqual(env.ticks, [1, 2]);
  });

  // Stops stepping immediately once isActive returns false.
  it("ignores timer callbacks once isActive becomes false", () => {
    const env = makeClockFixture([1, 2]);
    let active = true;
    startPendulumClockLoop({
      clock: env.clock,
      every: env.every,
      onTick: (st) => env.ticks.push(st.totalTicks),
      isActive: () => active,
    });
    assert.equal(env.stepCount(), 1);
    active = false;
    env.timers[0][0]();
    assert.equal(env.stepCount(), 1);
  });

  // Respects maxPrimeSteps when no beat arrives during startup priming.
  it("stops priming after maxPrimeSteps if no tick occurs", () => {
    const env = makeClockFixture([]);
    startPendulumClockLoop({
      clock: env.clock,
      every: env.every,
      onTick: (st) => env.ticks.push(st.totalTicks),
      maxPrimeSteps: 5,
    });
    assert.equal(env.stepCount(), 5);
    assert.equal(env.ticks.length, 0);
  });
});
