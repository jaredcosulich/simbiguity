// rhythms.js — browser API for simbiguity-rhythms-wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import { decodeFirefliesOutput, firefliesMethods } from "./rhythms-fireflies.js";

export { decodeFirefliesOutput };

/** Export prefix of the rhythms bridge. */
export const ENGINE = "rhythms";

/** Browser ABI version spoken by this module (`rhythms_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of `simbiguity_rhythms_wasm.wasm`, checked at load time. */
export const EXPORTS = Object.freeze([
  "rhythms_abi_version",
  "rhythms_cortex_eval",
  "rhythms_fireflies_eval",
  "rhythms_fireflies_live_init",
  "rhythms_fireflies_live_step",
  "rhythms_fireflies_torch_pulse",
  "rhythms_kuramoto_eval",
  "rhythms_kuramoto_live_init",
  "rhythms_kuramoto_live_step",
  "rhythms_last_error_len",
  "rhythms_last_error_ptr",
  "rhythms_out_len",
  "rhythms_out_ptr",
  "rhythms_pair_eval",
  "rhythms_pair_live_init",
  "rhythms_pair_live_step",
  "rhythms_wilson_cowan_eval",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the rhythms WASM bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [source]
 */
export async function loadRhythms(
  source = new URL("../../pkg/simbiguity_rhythms_wasm.wasm", import.meta.url),
) {
  return rhythmsApi(await loadBridge(source, SPEC));
}

/** Wraps already-instantiated exports after ABI checks. */
export function rhythmsFromExports(exports) {
  return rhythmsApi(bridgeFromExports(exports, SPEC));
}

/** Decodes raw output from `rhythms_kuramoto_eval` / `rhythms_kuramoto_live_*`. */
export function decodeKuramotoOutput(raw) {
  const [r, psi, criticalCoupling, rTheory, nRaw] = raw;
  const n = Math.round(nRaw);
  const phases = new Array(n);
  const frequencies = new Array(n);
  let idx = 5;
  for (let i = 0; i < n; i++) phases[i] = raw[idx++];
  for (let i = 0; i < n; i++) frequencies[i] = raw[idx++];
  const histLen = Math.round(raw[idx++]);
  const history = new Array(histLen);
  for (let i = 0; i < histLen; i++) {
    history[i] = { t: raw[idx++], r: raw[idx++] };
  }
  return {
    r,
    psi,
    criticalCoupling,
    theoreticalOrder: Number.isFinite(rTheory) ? rTheory : null,
    phases,
    frequencies,
    history,
  };
}

/** Decodes raw output from `rhythms_pair_eval` / `rhythms_pair_live_*`. */
export function decodePairOutput(raw) {
  const [lockedRaw, lockedPhase, beatPeriod, theta1, theta2, phi, nRaw] = raw;
  const n = Math.round(nRaw);
  const history = new Array(n);
  let idx = 7;
  for (let i = 0; i < n; i++) {
    history[i] = {
      t: raw[idx++],
      theta1: raw[idx++],
      theta2: raw[idx++],
      phi: raw[idx++],
    };
  }
  return {
    isLocked: lockedRaw >= 0.5,
    lockedPhase: Number.isFinite(lockedPhase) ? lockedPhase : null,
    beatPeriod: Number.isFinite(beatPeriod) ? beatPeriod : null,
    theta1,
    theta2,
    phi,
    history,
  };
}

/** Decodes raw output from `rhythms_cortex_eval`. */
export function decodeCortexOutput(raw) {
  const [peakFreqHz, alphaBandShare, vMinMv, vMaxMv, vMeanMv, traceLenRaw] = raw;
  const traceLen = Math.round(traceLenRaw);
  const trace = new Array(traceLen);
  let idx = 6;
  for (let i = 0; i < traceLen; i++) {
    trace[i] = { t: raw[idx++], v: raw[idx++] };
  }
  const psdLen = Math.round(raw[idx++]);
  const spectrum = new Array(psdLen);
  for (let i = 0; i < psdLen; i++) {
    spectrum[i] = { freqHz: raw[idx++], power: raw[idx++] };
  }
  return {
    peakFreqHz,
    alphaBandShare,
    vMinMv,
    vMaxMv,
    vMeanMv,
    peakToPeakMv: vMaxMv - vMinMv,
    trace,
    spectrum,
  };
}

/** Decodes raw output from `rhythms_wilson_cowan_eval`. */
export function decodeWilsonCowanOutput(raw) {
  const [eFinal, iFinal, eMin, eMax, traceLenRaw] = raw;
  const traceLen = Math.round(traceLenRaw);
  const trace = new Array(traceLen);
  let idx = 5;
  for (let i = 0; i < traceLen; i++) {
    trace[i] = { t: raw[idx++], e: raw[idx++], i: raw[idx++] };
  }
  return { eFinal, iFinal, eMin, eMax, amplitude: eMax - eMin, trace };
}

function rhythmsApi(bridge) {
  const w = bridge.exports;
  const readOut = () => {
    const len = w.rhythms_out_len();
    if (len === 0) return [];
    return Array.from(bridge.f64(w.rhythms_out_ptr(), len));
  };

  return {
    abiVersion: bridge.abiVersion,

    evalKuramoto({
      n = 48,
      centerOmega = 3.2,
      gamma = 0.5,
      coupling = 2.0,
      noise = 0.0,
      duration = 12.0,
      dt = 0.02,
      seed = 42,
    } = {}) {
      bridge.check(
        w.rhythms_kuramoto_eval(n, centerOmega, gamma, coupling, noise, duration, dt, BigInt(seed)),
      );
      return decodeKuramotoOutput(readOut());
    },

    initLiveKuramoto({
      n = 48,
      centerOmega = 3.2,
      gamma = 0.5,
      coupling = 2.0,
      noise = 0.0,
      seed = 42,
    } = {}) {
      bridge.check(
        w.rhythms_kuramoto_live_init(n, centerOmega, gamma, coupling, noise, BigInt(seed)),
      );
      return decodeKuramotoOutput(readOut());
    },

    stepLiveKuramoto({ coupling = 2.0, noise = 0.0, steps = 1, dt = 0.02 } = {}) {
      bridge.check(w.rhythms_kuramoto_live_step(coupling, noise, steps, dt));
      return decodeKuramotoOutput(readOut());
    },

    evalPair({
      omega1 = 3.25,
      omega2 = 2.75,
      coupling = 1.0,
      antiPhase = false,
      phi0 = 0.9,
      duration = 20.0,
      dt = 0.02,
    } = {}) {
      bridge.check(
        w.rhythms_pair_eval(omega1, omega2, coupling, antiPhase ? 1 : 0, phi0, duration, dt),
      );
      return decodePairOutput(readOut());
    },

    initLivePair({
      omega1 = 3.25,
      omega2 = 2.75,
      coupling = 1.0,
      antiPhase = false,
      phi0 = 0.9,
    } = {}) {
      bridge.check(w.rhythms_pair_live_init(omega1, omega2, coupling, antiPhase ? 1 : 0, phi0));
      return decodePairOutput(readOut());
    },

    stepLivePair({
      omega1 = 3.25,
      omega2 = 2.75,
      coupling = 1.0,
      antiPhase = false,
      steps = 1,
      dt = 0.02,
    } = {}) {
      bridge.check(
        w.rhythms_pair_live_step(omega1, omega2, coupling, antiPhase ? 1 : 0, steps, dt),
      );
      return decodePairOutput(readOut());
    },

    evalCortex({
      inputMean = 220.0,
      inputNoise = 1.5,
      warmupS = 2.0,
      durationS = 4.096,
      sampleRateHz = 250.0,
      seed = 42,
    } = {}) {
      bridge.check(
        w.rhythms_cortex_eval(inputMean, inputNoise, warmupS, durationS, sampleRateHz, BigInt(seed)),
      );
      return decodeCortexOutput(readOut());
    },

    evalWilsonCowan({ pExt = 1.25, qExt = 0.0, durationS = 0.5, dt = 0.001, seed = 42 } = {}) {
      bridge.check(w.rhythms_wilson_cowan_eval(pExt, qExt, durationS, dt, BigInt(seed)));
      return decodeWilsonCowanOutput(readOut());
    },

    ...firefliesMethods(bridge, readOut),
  };
}
