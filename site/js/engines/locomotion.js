// locomotion.js — browser API for simbiguity-locomotion-wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import {
  FLIGHT_REGIME_NAMES,
  FLY_MODES,
  FLYER_PRESETS,
  SWIM_MODE_NAMES,
  SWIMMER_PRESETS,
  decodeFlyerOutput,
  decodeSwimmerOutput,
} from "./locomotion-decoders.js";

export {
  FLIGHT_REGIME_NAMES,
  FLY_MODES,
  FLYER_PRESETS,
  SWIM_MODE_NAMES,
  SWIMMER_PRESETS,
  decodeFlyerOutput,
  decodeSwimmerOutput,
};

/** Export prefix of the locomotion bridge. */
export const ENGINE = "locomotion";

/** Browser ABI version spoken by this module (`locomotion_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of `simbiguity_locomotion_wasm.wasm`, checked at load time. */
export const EXPORTS = Object.freeze([
  "locomotion_abi_version",
  "locomotion_diagrams_eval",
  "locomotion_eval",
  "locomotion_fly_eval",
  "locomotion_fly_live_init",
  "locomotion_fly_live_step",
  "locomotion_ground_height",
  "locomotion_last_error_len",
  "locomotion_last_error_ptr",
  "locomotion_live_init",
  "locomotion_live_step",
  "locomotion_out_len",
  "locomotion_out_ptr",
  "locomotion_swim_eval",
  "locomotion_swim_live_init",
  "locomotion_swim_live_step",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/** Species enum codes matching `simbiguity-locomotion-wasm`. */
export const SPECIES = Object.freeze({
  human: 0,
  dog: 1,
  horse: 2,
  cat: 3,
});

/** Gait names indexed by the numeric gait code emitted by WASM. */
export const GAIT_NAMES = Object.freeze([
  "walk",
  "run",
  "trot",
  "pace",
  "canter",
  "gallop",
]);

/** Gait override codes accepted by `locomotion_eval` / `locomotion_live_*`. */
export const GAIT_CODES = Object.freeze({
  auto: -1,
  walk: 0,
  run: 1,
  trot: 2,
  pace: 3,
  canter: 4,
  gallop: 5,
});

/** Built-in terrain profile codes. */
export const TERRAIN = Object.freeze({
  flat: 0,
  bumpy: 1,
});

/**
 * Fetches, instantiates and checks the locomotion WASM bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [source]
 */
export async function loadLocomotion(
  source = new URL("../../pkg/simbiguity_locomotion_wasm.wasm", import.meta.url),
) {
  return locomotionApi(await loadBridge(source, SPEC));
}

/** Wraps already-instantiated exports after ABI checks. */
export function locomotionFromExports(exports) {
  return locomotionApi(bridgeFromExports(exports, SPEC));
}

/** Decodes raw `f64` output from `locomotion_eval` or `locomotion_live_*`. */
export function decodeAnimalOutput(raw) {
  const time = raw[0];
  const position = { x: raw[1], y: raw[2], z: raw[3] };
  const velocity = { x: raw[4], y: raw[5], z: raw[6] };
  const speed = raw[7];
  const targetSpeed = raw[8];
  const froude = raw[9];
  const gaitIndex = Math.round(raw[10]);
  const gait = GAIT_NAMES[gaitIndex] ?? "walk";
  const dutyFactor = raw[11];
  const strideFreqHz = raw[12];
  const pitchRad = raw[13];
  const legLength = raw[14];
  const torsoLength = raw[15];
  const terrainKind = Math.round(raw[16]);
  const legCount = Math.round(raw[17]);

  let idx = 18;
  const legs = new Array(legCount);
  for (let i = 0; i < legCount; i++) {
    legs[i] = {
      hipX: raw[idx++],
      hipY: raw[idx++],
      kneeX: raw[idx++],
      kneeY: raw[idx++],
      footX: raw[idx++],
      footY: raw[idx++],
      hipRad: raw[idx++],
      kneeRad: raw[idx++],
      inContact: raw[idx++] >= 0.5,
      phase: raw[idx++],
    };
  }

  const histLen = Math.round(raw[idx++] ?? 0);
  const history = new Array(histLen);
  for (let i = 0; i < histLen; i++) {
    history[i] = {
      t: raw[idx++],
      x: raw[idx++],
      y: raw[idx++],
      speed: raw[idx++],
      contacts: [
        raw[idx++] >= 0.5,
        raw[idx++] >= 0.5,
        raw[idx++] >= 0.5,
        raw[idx++] >= 0.5,
      ].slice(0, legCount),
    };
  }

  return {
    time,
    position,
    velocity,
    speed,
    targetSpeed,
    froude,
    gait,
    dutyFactor,
    strideFreqHz,
    pitchRad,
    legLength,
    torsoLength,
    terrainKind,
    legCount,
    legs,
    history,
  };
}

/** Decodes raw `f64` output from `locomotion_diagrams_eval`. */
export function decodeDiagramsOutput(raw) {
  const count = Math.round(raw[0] ?? 0);
  const items = new Array(count);
  let idx = 1;
  for (let g = 0; g < count; g++) {
    const gaitIndex = Math.round(raw[idx++]);
    const gait = GAIT_NAMES[gaitIndex] ?? "walk";
    const speed = raw[idx++];
    const froude = raw[idx++];
    const dutyFactor = raw[idx++];
    const strideFreqHz = raw[idx++];
    const phaseOffsets = [raw[idx++], raw[idx++], raw[idx++], raw[idx++]];
    const sampleCount = Math.round(raw[idx++]);
    const samples = new Array(sampleCount);
    for (let s = 0; s < sampleCount; s++) {
      samples[s] = {
        t: raw[idx++],
        contacts: [
          raw[idx++] >= 0.5,
          raw[idx++] >= 0.5,
          raw[idx++] >= 0.5,
          raw[idx++] >= 0.5,
        ],
      };
    }
    items[g] = { gait, speed, froude, dutyFactor, strideFreqHz, phaseOffsets, samples };
  }
  return items;
}

function locomotionApi(bridge) {
  const w = bridge.exports;
  const readOut = () => {
    const len = w.locomotion_out_len();
    if (len === 0) return [];
    return Array.from(bridge.f64(w.locomotion_out_ptr(), len));
  };

  return {
    bridge,
    abiVersion: bridge.abiVersion,

    groundHeight(terrain = "flat", x = 0) {
      const code = typeof terrain === "number" ? terrain : (TERRAIN[terrain] ?? 0);
      return w.locomotion_ground_height(code, x);
    },

    evalAnimal({
      species = "horse",
      speed = 1.6,
      gait = "auto",
      terrain = "flat",
      duration = 3.0,
      dt = 1 / 60,
      seed = 42,
    } = {}) {
      const spCode = typeof species === "number" ? species : (SPECIES[species] ?? SPECIES.horse);
      const gaitCode = typeof gait === "number" ? gait : (GAIT_CODES[gait] ?? GAIT_CODES.auto);
      const terrCode = typeof terrain === "number" ? terrain : (TERRAIN[terrain] ?? TERRAIN.flat);
      bridge.check(
        w.locomotion_eval(spCode, speed, gaitCode, terrCode, duration, dt, BigInt(seed)),
      );
      return decodeAnimalOutput(readOut());
    },

    initLive({
      species = "horse",
      speed = 1.6,
      gait = "auto",
      terrain = "flat",
      seed = 42,
    } = {}) {
      const spCode = typeof species === "number" ? species : (SPECIES[species] ?? SPECIES.horse);
      const gaitCode = typeof gait === "number" ? gait : (GAIT_CODES[gait] ?? GAIT_CODES.auto);
      const terrCode = typeof terrain === "number" ? terrain : (TERRAIN[terrain] ?? TERRAIN.flat);
      bridge.check(w.locomotion_live_init(spCode, speed, gaitCode, terrCode, BigInt(seed)));
      return decodeAnimalOutput(readOut());
    },

    stepLive({ speed = 1.6, gait = "auto", steps = 1, dt = 1 / 60 } = {}) {
      const gaitCode = typeof gait === "number" ? gait : (GAIT_CODES[gait] ?? GAIT_CODES.auto);
      bridge.check(w.locomotion_live_step(speed, gaitCode, steps, dt));
      return decodeAnimalOutput(readOut());
    },

    evalDiagrams({ dt = 1 / 60, seed = 42 } = {}) {
      bridge.check(w.locomotion_diagrams_eval(dt, BigInt(seed)));
      return decodeDiagramsOutput(readOut());
    },

    evalSwimmer({
      preset = "trout",
      freqHz = -1,
      ampM = -1,
      duration = 3.5,
      dt = 1 / 60,
      seed = 42,
    } = {}) {
      const code = typeof preset === "number" ? preset : (SWIMMER_PRESETS[preset] ?? 0);
      bridge.check(w.locomotion_swim_eval(code, freqHz, ampM, duration, dt, BigInt(seed)));
      return decodeSwimmerOutput(readOut());
    },

    initSwimLive({ slot = 0, preset = "trout", freqHz = -1, ampM = -1, seed = 42 } = {}) {
      const code = typeof preset === "number" ? preset : (SWIMMER_PRESETS[preset] ?? 0);
      bridge.check(w.locomotion_swim_live_init(slot, code, freqHz, ampM, BigInt(seed)));
      return decodeSwimmerOutput(readOut());
    },

    stepSwimLive({ slot = 0, freqHz = -1, ampM = -1, steps = 1, dt = 1 / 60 } = {}) {
      bridge.check(w.locomotion_swim_live_step(slot, freqHz, ampM, steps, dt));
      return decodeSwimmerOutput(readOut());
    },

    evalFlyer({
      preset = "pigeon",
      mode = "normal",
      targetSpeed = 13.5,
      throttle = 1.0,
      duration = 5.0,
      dt = 1 / 60,
      seed = 42,
    } = {}) {
      const code = typeof preset === "number" ? preset : (FLYER_PRESETS[preset] ?? 0);
      const modeCode = typeof mode === "number" ? mode : (FLY_MODES[mode] ?? 0);
      bridge.check(
        w.locomotion_fly_eval(code, modeCode, targetSpeed, throttle, duration, dt, BigInt(seed)),
      );
      return decodeFlyerOutput(readOut());
    },

    initFlyLive({
      preset = "pigeon",
      mode = "normal",
      targetSpeed = 13.5,
      throttle = 1.0,
      seed = 42,
    } = {}) {
      const code = typeof preset === "number" ? preset : (FLYER_PRESETS[preset] ?? 0);
      const modeCode = typeof mode === "number" ? mode : (FLY_MODES[mode] ?? 0);
      bridge.check(w.locomotion_fly_live_init(code, modeCode, targetSpeed, throttle, BigInt(seed)));
      return decodeFlyerOutput(readOut());
    },

    stepFlyLive({ targetSpeed = 13.5, throttle = 1.0, steps = 1, dt = 1 / 60 } = {}) {
      bridge.check(w.locomotion_fly_live_step(targetSpeed, throttle, steps, dt));
      return decodeFlyerOutput(readOut());
    },
  };
}
