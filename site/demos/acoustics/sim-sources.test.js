import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  BOOK_MASS_KG,
  CLOCK_SLOT,
  CLOCK_START_ACTION,
  SIM_DT,
  createPendulumClock,
  createSimSources,
  simulateBookDrop,
  synthesizeWaveSource,
} from "./sim-sources.js";

/** Builds a fake waves facade tracking creation, excitation, recording, and disposal. */
function fakeWaves({ throwOnRecord = false } = {}) {
  const calls = [];
  let freed = 0;
  const makeInst = (kind, spec) => {
    calls.push([kind, spec]);
    return {
      excite: (a, b) => calls.push(["excite", a, b]),
      record: (dur) => {
        calls.push(["record", dur]);
        if (throwOnRecord) throw new Error("record boom");
        return new Float32Array([0.25, -0.5, 0.125]);
      },
      measuredFundamental: () => (kind === "string" ? 110.1 : 261.9),
      resonance: () => (kind === "string" ? 110.0 : 262.0),
      free: () => { freed += 1; },
    };
  };
  return {
    calls,
    freed: () => freed,
    waves: {
      string: (spec) => makeInst("string", spec),
      pipe: (spec) => makeInst("pipe", spec),
    },
  };
}

/** Builds a fake physics mechanisms exports table driving a pendulum clock. */
function fakeMechExports({ handle = 7, actStatus = 0, ticksPerFrame = 0 } = {}) {
  const calls = [];
  let ticks = 0;
  let elapsed = 0;
  let freed = 0;
  const exports = {
    physics_mech_new: () => { calls.push(["new"]); return handle; },
    physics_mech_act: (h, action) => { calls.push(["act", h, action]); return actStatus; },
    physics_mech_frame: (h, dt) => {
      calls.push(["frame", h, dt]);
      elapsed += dt;
      if (ticksPerFrame > 0) {
        ticks += ticksPerFrame;
      } else if (elapsed >= 1.0 - 1e-9) {
        ticks += Math.floor(elapsed + 1e-9);
        elapsed -= Math.floor(elapsed + 1e-9);
      }
    },
    physics_mech_readout: (h, slot) => {
      if (slot === CLOCK_SLOT.ticks) return ticks;
      if (slot === CLOCK_SLOT.interval) return ticks >= 2 ? 1.002 : 0;
      if (slot === CLOCK_SLOT.length) return 0.994;
      return 0;
    },
    physics_mech_free: (h) => { calls.push(["free", h]); freed += 1; },
  };
  return { exports, calls, freed: () => freed };
}

describe("synthesizeWaveSource", () => {
  // Synthesizes a plucked string buffer, reads its fundamental pitch, and frees the handle.
  it("synthesizes a waves string preset and frees the instrument", () => {
    const f = fakeWaves();
    const res = synthesizeWaveSource(f.waves, "string");
    assert.equal(res.sourceId, "string");
    assert.equal(res.sampleCount, 3);
    assert.equal(res.fundamentalHz, 110.1);
    assert.equal(res.predictedHz, 110.0);
    assert.equal(f.calls[0][0], "string");
    assert.deepEqual(f.calls[1], ["excite", 0.2, 0.005]);
    assert.deepEqual(f.calls[2], ["record", 2.0]);
    assert.equal(f.freed(), 1);
  });

  // Synthesizes an organ pipe preset using pipe excitation parameters and frees the handle.
  it("synthesizes a waves organ pipe preset and frees the instrument", () => {
    const f = fakeWaves();
    const res = synthesizeWaveSource(f.waves, "stopped-pipe");
    assert.equal(res.sourceId, "stopped-pipe");
    assert.equal(res.sampleCount, 3);
    assert.equal(f.calls[0][0], "pipe");
    assert.equal(f.calls[0][1].closed, true);
    assert.deepEqual(f.calls[1], ["excite", 0, 1]);
    assert.equal(f.freed(), 1);
  });

  // Refuses non-waves presets such as clock or unknown ids normalized to clock.
  it("throws when asked to synthesize a non-waves source", () => {
    const f = fakeWaves();
    assert.throws(() => synthesizeWaveSource(f.waves, "clock"), /not a waves sound source/);
    assert.throws(() => synthesizeWaveSource(f.waves, "unknown"), /not a waves sound source/);
  });

  // Always frees the WASM instrument handle even if recording throws.
  it("frees the instrument handle when recording fails", () => {
    const f = fakeWaves({ throwOnRecord: true });
    assert.throws(() => synthesizeWaveSource(f.waves, "piano"), /record boom/);
    assert.equal(f.freed(), 1);
  });
});

describe("simulateBookDrop", () => {
  // Picks the strongest positive impact per step, computes peaks, and frees the world.
  it("collects strongest rigid-body impacts per step and frees the world", () => {
    let stepIdx = 0;
    let freed = 0;
    const stepHits = [
      [],
      [
        { impulse: 1.2, speed: 1.8, x: 0, y: 0, kind: 1 },
        { impulse: 4.5, speed: 4.4, x: 0.1, y: 0, kind: 1 },
      ],
      [{ impulse: 0, speed: 0, x: 0, y: 0, kind: 1 }],
      [{ impulse: 1.9, speed: 2.1, x: 0.2, y: 0, kind: 1 }],
    ];
    const World = {
      create: (scene) => {
        assert.equal(scene, "box_drop");
        return {
          step: () => { stepIdx += 1; },
          impacts: () => stepHits[stepIdx - 1] ?? [],
          free: () => { freed += 1; },
        };
      },
    };
    const res = simulateBookDrop(World, { dt: 0.02, steps: 4 });
    assert.equal(res.massKg, BOOK_MASS_KG);
    assert.equal(res.impactCount, 2);
    assert.equal(res.peakImpulse, 4.5);
    assert.equal(res.peakSpeed, 4.4);
    assert.equal(res.events[0].time, 0.04);
    assert.equal(res.events[1].time, 0.08);
    assert.equal(freed, 1);
  });

  // Returns an empty summary and still frees the world when no impacts occur.
  it("returns zero impacts when nothing collides", () => {
    let freed = 0;
    const World = {
      create: () => ({
        step: () => {},
        impacts: () => [],
        free: () => { freed += 1; },
      }),
    };
    const res = simulateBookDrop(World, { dt: SIM_DT, steps: 5 });
    assert.equal(res.impactCount, 0);
    assert.equal(res.peakImpulse, 0);
    assert.deepEqual(res.events, []);
    assert.equal(freed, 1);
  });

  // Frees the WASM world even when stepping throws an error.
  it("frees the world when stepping throws", () => {
    let freed = 0;
    const World = {
      create: () => ({
        step: () => { throw new Error("step error"); },
        impacts: () => [],
        free: () => { freed += 1; },
      }),
    };
    assert.throws(() => simulateBookDrop(World, { dt: SIM_DT, steps: 2 }), /step error/);
    assert.equal(freed, 1);
  });
});

describe("createPendulumClock", () => {
  // Starts the seconds-pendulum escapement, tracks deltaTicks per step, and frees idempotently.
  it("starts the escapement tracks deltaTicks and frees idempotently", () => {
    const mech = fakeMechExports();
    const clock = createPendulumClock(mech.exports);
    assert.deepEqual(mech.calls.slice(0, 2), [["new"], ["act", 7, CLOCK_START_ACTION]]);

    const s1 = clock.step(0.5);
    assert.equal(s1.deltaTicks, 0);
    assert.equal(s1.totalTicks, 0);

    const s2 = clock.step(0.5);
    assert.equal(s2.deltaTicks, 1);
    assert.equal(s2.totalTicks, 1);
    assert.equal(s2.lengthM, 0.994);

    clock.free();
    clock.free();
    assert.equal(mech.freed(), 1);
    assert.equal(clock.step(1.0).deltaTicks, 0);
  });

  // Throws when mechanism creation returns a null handle.
  it("throws when mechanism allocation returns zero", () => {
    const mech = fakeMechExports({ handle: 0 });
    assert.throws(() => createPendulumClock(mech.exports), /failed to create pendulum clock/);
  });

  // Frees the allocated handle and throws when the start action returns a negative status.
  it("frees the handle when starting the clock action fails", () => {
    const mech = fakeMechExports({ actStatus: -2 });
    assert.throws(() => createPendulumClock(mech.exports), /failed to start pendulum clock/);
    assert.equal(mech.freed(), 1);
  });
});

describe("createSimSources", () => {
  // Lazily loads waves once, caches synthesized buffers per source id, and probes the pendulum clock.
  it("caches waves synthesis and lazily loads physics for drop and clock", async () => {
    let wavesLoads = 0;
    let physicsLoads = 0;
    const f = fakeWaves();
    const mech = fakeMechExports();
    const World = {
      create: () => ({
        step: () => {},
        impacts: () => [{ impulse: 3.1, speed: 3.1, x: 0, y: 0, kind: 1 }],
        free: () => {},
      }),
    };
    const sources = createSimSources({
      loadWaves: async () => { wavesLoads += 1; return { waves: f.waves }; },
      loadPhysics: async () => { physicsLoads += 1; return { World, bridge: { exports: mech.exports } }; },
    });

    assert.equal(wavesLoads, 0);
    assert.equal(physicsLoads, 0);

    const w1 = await sources.synthesizeWave("string");
    const w2 = await sources.synthesizeWave("string");
    assert.strictEqual(w1, w2);
    assert.equal(wavesLoads, 1);
    assert.equal(f.freed(), 1);

    const drop = await sources.simulateDrop({ dt: SIM_DT, steps: 2 });
    assert.equal(drop.impactCount, 2);
    assert.equal(physicsLoads, 1);

    const probe = await sources.probeClock(2.1);
    assert.equal(probe.totalTicks, 2);
    assert.equal(physicsLoads, 1);
    assert.equal(mech.freed(), 1);
  });

  // Resets failed loader promises so a subsequent retry can succeed after a transient error.
  it("clears cached loader promise after a transient load failure", async () => {
    let attempt = 0;
    const f = fakeWaves();
    const sources = createSimSources({
      loadWaves: async () => {
        attempt += 1;
        if (attempt === 1) throw new Error("network blip");
        return { waves: f.waves };
      },
      loadPhysics: async () => { throw new Error("unused"); },
    });
    await assert.rejects(() => sources.synthesizeWave("open-pipe"), /network blip/);
    const ok = await sources.synthesizeWave("open-pipe");
    assert.equal(ok.sourceId, "open-pipe");
    assert.equal(attempt, 2);
  });
});
