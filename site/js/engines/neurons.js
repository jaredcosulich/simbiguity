// neurons.js — browser API for simbiguity-neurons-wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import {
  decodeAxonPropagate,
  decodeFiCurve,
  decodeHelmholtz,
  decodeHh,
  decodeOscillator,
} from "./neurons-decode.js";

/** Export prefix of the neurons bridge. */
export const ENGINE = "neurons";

/** Browser ABI version spoken by this module (`neurons_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of `simbiguity_neurons_wasm.wasm`, checked at load time. */
export const EXPORTS = Object.freeze([
  "neurons_abi_version",
  "neurons_alloc_f64",
  "neurons_axon_helmholtz",
  "neurons_axon_propagate",
  "neurons_free_f64",
  "neurons_hh_simulate",
  "neurons_last_error_len",
  "neurons_last_error_ptr",
  "neurons_lif_fi_curve",
  "neurons_metrics_ptr",
  "neurons_network_oscillator",
  "neurons_out_len",
  "neurons_out_ptr",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the neurons WASM bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [source]
 */
export async function loadNeurons(
  source = new URL("../../pkg/simbiguity_neurons_wasm.wasm", import.meta.url),
) {
  return neuronsApi(await loadBridge(source, SPEC));
}

/** Wraps already-instantiated exports after ABI checks. */
export function neuronsFromExports(exports) {
  return neuronsApi(bridgeFromExports(exports, SPEC));
}

function neuronsApi(bridge) {
  const w = bridge.exports;

  function readOut() {
    const ptr = w.neurons_out_ptr();
    const len = w.neurons_out_len();
    return len > 0 ? Array.from(bridge.f64(ptr, len)) : [];
  }

  function readMetrics() {
    return Array.from(bridge.f64(w.neurons_metrics_ptr(), 8));
  }

  return {
    bridge,

    simulateHh({
      pulse1Ua = 15.0,
      pulse1StartMs = 2.0,
      pulse1DurMs = 1.0,
      pulse2Ua = 0.0,
      pulse2StartMs = 0.0,
      pulse2DurMs = 0.0,
      tempC = 6.3,
      durationMs = 25.0,
      dtMs = 0.02,
    } = {}) {
      const n = bridge.check(
        w.neurons_hh_simulate(
          pulse1Ua,
          pulse1StartMs,
          pulse1DurMs,
          pulse2Ua,
          pulse2StartMs,
          pulse2DurMs,
          tempC,
          durationMs,
          dtMs,
        ),
      );
      return decodeHh(readOut(), readMetrics(), n);
    },

    simulateLifFiCurve({
      vRestMv = -70.0,
      vThMv = -55.0,
      rMohm = 10.0,
      tauMs = 10.0,
      refractoryMs = 0.0,
      iMinNa = 0.0,
      iMaxNa = 4.0,
      count = 41,
    } = {}) {
      const n = bridge.check(
        w.neurons_lif_fi_curve(vRestMv, vThMv, rMohm, tauMs, refractoryMs, iMinNa, iMaxNa, count),
      );
      return decodeFiCurve(readOut(), readMetrics(), n);
    },

    propagateAxon({
      myelinated = false,
      diameterUm = 476.0,
      rIOhmCm = 35.4,
      tempC = 18.5,
      stimEnd = 0,
      durationMs = 6.0,
      dtMs = 0.01,
    } = {}) {
      bridge.check(
        w.neurons_axon_propagate(
          myelinated ? 1 : 0,
          diameterUm,
          rIOhmCm,
          tempC,
          stimEnd,
          durationMs,
          dtMs,
        ),
      );
      return decodeAxonPropagate(readOut(), readMetrics());
    },

    runHelmholtz({
      myelinated = false,
      diameterUm = 476.0,
      rIOhmCm = 35.4,
      tempC = 18.5,
      durationMs = 7.0,
      dtMs = 0.01,
    } = {}) {
      const n = bridge.check(
        w.neurons_axon_helmholtz(
          myelinated ? 1 : 0,
          diameterUm,
          rIOhmCm,
          tempC,
          durationMs,
          dtMs,
        ),
      );
      return decodeHelmholtz(readOut(), readMetrics(), n);
    },

    simulateOscillator({
      inhibitionG = 1.2,
      driveUa = 10.0,
      tauSynMs = 1.5,
      delayMs = 0.5,
      durationMs = 120.0,
      dtMs = 0.02,
    } = {}) {
      const n = bridge.check(
        w.neurons_network_oscillator(inhibitionG, driveUa, tauSynMs, delayMs, durationMs, dtMs),
      );
      return decodeOscillator(readOut(), readMetrics(), n);
    },
  };
}
