// sim-sources.js — Simulation sound sources wired into the Acoustics demo:
//   1. Waves strings and pipes (`simbiguity-waves-wasm`)
//   2. Pendulum escapement clock ticks (`simbiguity-physics-wasm` mechanisms)
//   3. Rigid-body contact impulses (`simbiguity-physics-wasm` box drop)
//
// `simbiguity-audio` never imports `simbiguity-waves` or `simbiguity-physics`;
// this module couples them in the demo layer as plain samples and impulses.

import { loadWaves as defaultLoadWaves } from "../../js/engines/waves.js";
import { loadPhysics as defaultLoadPhysics } from "../../js/engines/physics.js";
import { SOURCE_PRESETS, normalizeSource } from "./source-presets.js";

/** Fixed physics step used when probing the pendulum clock or rigid-body drop, s. */
export const SIM_DT = 1 / 60;

/** Mass of the rigid-body book dropped onto the listener's room floor, kg. */
export const BOOK_MASS_KG = 1.0;

/** Number of 60 Hz steps simulated for a rigid-body book drop (2.5 s). */
export const DROP_STEPS = 150;

/** Mechanisms action code that starts the seconds-pendulum escapement clock. */
export const CLOCK_START_ACTION = 14;

/** Readout slot indices for the seconds-pendulum escapement in `physics_mech_readout`. */
export const CLOCK_SLOT = Object.freeze({
  ticks: 25,
  interval: 26,
  length: 27,
});

/**
 * Synthesizes a dry mono buffer from `simbiguity-waves` for a string or pipe
 * preset, freeing the WASM instrument handle before returning.
 */
export function synthesizeWaveSource(waves, sourceId) {
  const preset = SOURCE_PRESETS[normalizeSource(sourceId)];
  if (!preset || (preset.kind !== "wave-string" && preset.kind !== "wave-pipe")) {
    throw new Error(`not a waves sound source: ${sourceId}`);
  }
  const inst = preset.kind === "wave-string"
    ? waves.string(preset.spec)
    : waves.pipe(preset.spec);
  try {
    if (preset.kind === "wave-string") {
      inst.excite(preset.pluckPos, preset.pluckAmp);
    } else {
      inst.excite(0, 1);
    }
    const samples = inst.record(preset.durationS);
    const fundamentalHz = inst.measuredFundamental();
    const predictedHz = inst.resonance(1);
    return {
      sourceId: preset.id,
      label: preset.label,
      samples,
      fundamentalHz,
      predictedHz,
      sampleCount: samples.length,
    };
  } finally {
    inst.free();
  }
}

/**
 * Steps a real rigid-body drop (`World.create("box_drop")`) in
 * `simbiguity-physics` and returns every resolved floor/body contact impulse
 * above the resting threshold, freeing the WASM world before returning.
 */
export function simulateBookDrop(World, { dt = SIM_DT, steps = DROP_STEPS } = {}) {
  const world = World.create("box_drop");
  const events = [];
  let peakImpulse = 0;
  let peakSpeed = 0;
  try {
    for (let step = 0; step < steps; step++) {
      world.step(dt);
      const hits = world.impacts();
      if (!hits || hits.length === 0) continue;
      const strongest = hits.reduce((best, cur) => (cur.impulse > best.impulse ? cur : best), hits[0]);
      if (Number.isFinite(strongest.impulse) && strongest.impulse > 0) {
        events.push({
          time: (step + 1) * dt,
          impulse: strongest.impulse,
          speed: strongest.speed,
          x: strongest.x,
          y: strongest.y,
          kind: strongest.kind,
        });
        if (strongest.impulse > peakImpulse) peakImpulse = strongest.impulse;
        if (strongest.speed > peakSpeed) peakSpeed = strongest.speed;
      }
    }
  } finally {
    world.free();
  }
  return {
    massKg: BOOK_MASS_KG,
    events,
    impactCount: events.length,
    peakImpulse,
    peakSpeed,
  };
}

/**
 * Wraps the `simbiguity-physics-wasm` seconds-pendulum escapement mechanism
 * (`physics_mech_*`) so every tick comes from the simulated pendulum counter
 * rather than a JavaScript `setInterval`.
 */
export function createPendulumClock(w) {
  const handle = w.physics_mech_new();
  if (!handle) throw new Error("failed to create pendulum clock mechanism");
  const startStatus = w.physics_mech_act(handle, CLOCK_START_ACTION);
  if (startStatus < 0) {
    w.physics_mech_free(handle);
    throw new Error(`failed to start pendulum clock (status ${startStatus})`);
  }
  let freed = false;
  let lastTicks = Math.max(0, Math.round(w.physics_mech_readout(handle, CLOCK_SLOT.ticks) || 0));

  function readState() {
    const totalTicks = Math.max(0, Math.round(w.physics_mech_readout(handle, CLOCK_SLOT.ticks) || 0));
    const intervalS = w.physics_mech_readout(handle, CLOCK_SLOT.interval);
    const lengthM = w.physics_mech_readout(handle, CLOCK_SLOT.length);
    return {
      totalTicks,
      intervalS: Number.isFinite(intervalS) ? intervalS : 0,
      lengthM: Number.isFinite(lengthM) ? lengthM : 0.994,
    };
  }

  return {
    step(dt) {
      if (freed) return { deltaTicks: 0, totalTicks: lastTicks, intervalS: 0, lengthM: 0.994 };
      w.physics_mech_frame(handle, dt);
      const state = readState();
      const deltaTicks = state.totalTicks >= lastTicks ? state.totalTicks - lastTicks : 0;
      lastTicks = state.totalTicks;
      return { deltaTicks, ...state };
    },
    readState,
    free() {
      if (freed) return;
      freed = true;
      w.physics_mech_free(handle);
    },
  };
}

/**
 * Creates a lazy-loaded coordinator for the Acoustics demo's external
 * simulation engines (`simbiguity-waves-wasm` and `simbiguity-physics-wasm`).
 */
export function createSimSources({
  loadWaves = defaultLoadWaves,
  loadPhysics = defaultLoadPhysics,
  // preload:lazy — fetched only when a waves source is selected or played
  wavesWasmUrl = new URL("../../pkg/simbiguity_waves_wasm.wasm", import.meta.url),
  // preload:lazy — fetched only when the pendulum clock or rigid-body book drop runs
  physicsWasmUrl = new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
} = {}) {
  let wavesPromise = null;
  let physicsPromise = null;
  const waveCache = new Map();

  async function ensureWaves() {
    if (!wavesPromise) {
      wavesPromise = Promise.resolve(loadWaves(wavesWasmUrl))
        .then((loaded) => loaded?.waves ?? loaded)
        .catch((err) => {
          wavesPromise = null;
          throw err;
        });
    }
    return wavesPromise;
  }

  async function ensurePhysics() {
    if (!physicsPromise) {
      physicsPromise = Promise.resolve(loadPhysics(physicsWasmUrl))
        .catch((err) => {
          physicsPromise = null;
          throw err;
        });
    }
    return physicsPromise;
  }

  return {
    async synthesizeWave(sourceId) {
      const id = normalizeSource(sourceId);
      if (waveCache.has(id)) return waveCache.get(id);
      const waves = await ensureWaves();
      const result = synthesizeWaveSource(waves, id);
      waveCache.set(id, result);
      return result;
    },

    async simulateDrop(opts) {
      const { World } = await ensurePhysics();
      return simulateBookDrop(World, opts);
    },

    async createClock() {
      const { bridge } = await ensurePhysics();
      return createPendulumClock(bridge.exports);
    },

    async probeClock(seconds = 2.2) {
      const clock = await this.createClock();
      try {
        const steps = Math.max(1, Math.round(seconds / SIM_DT));
        let last = clock.readState();
        for (let i = 0; i < steps; i++) {
          last = clock.step(SIM_DT);
        }
        return last;
      } finally {
        clock.free();
      }
    },
  };
}
