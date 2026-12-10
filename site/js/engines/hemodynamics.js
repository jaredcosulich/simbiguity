// hemodynamics.js — browser API for simbiguity-hemodynamics-wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";

/** Export prefix of the hemodynamics bridge. */
export const ENGINE = "hemodynamics";

/** Browser ABI version spoken by this module (`hemodynamics_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of `simbiguity_hemodynamics_wasm.wasm`, checked at load time. */
export const EXPORTS = Object.freeze([
  "hemodynamics_abi_version",
  "hemodynamics_alloc_f64",
  "hemodynamics_balloon_simulate",
  "hemodynamics_free_f64",
  "hemodynamics_hrf_convolve_block",
  "hemodynamics_hrf_convolve_events",
  "hemodynamics_hrf_deconvolve",
  "hemodynamics_hrf_eval",
  "hemodynamics_last_error_len",
  "hemodynamics_last_error_ptr",
  "hemodynamics_metrics_ptr",
  "hemodynamics_out_len",
  "hemodynamics_out_ptr",
  "hemodynamics_windkessel_simulate",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the hemodynamics WASM bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [source]
 */
export async function loadHemodynamics(
  source = new URL("../../pkg/simbiguity_hemodynamics_wasm.wasm", import.meta.url),
) {
  return hemodynamicsApi(await loadBridge(source, SPEC));
}

/** Wraps already-instantiated exports after ABI checks. */
export function hemodynamicsFromExports(exports) {
  return hemodynamicsApi(bridgeFromExports(exports, SPEC));
}

function hemodynamicsApi(bridge) {
  const w = bridge.exports;

  function withF64Array(values, fn) {
    const len = values.length;
    const ptr = len > 0 ? w.hemodynamics_alloc_f64(len) : 0;
    if (len > 0) {
      bridge.f64(ptr, len).set(values);
    }
    try {
      return fn(ptr, len);
    } finally {
      if (len > 0) w.hemodynamics_free_f64(ptr, len);
    }
  }

  function readOut() {
    const ptr = w.hemodynamics_out_ptr();
    const len = w.hemodynamics_out_len();
    return len > 0 ? Array.from(bridge.f64(ptr, len)) : [];
  }

  return {
    bridge,

    hrfEval(tSeconds, gammaVariate = false) {
      return w.hemodynamics_hrf_eval(tSeconds, gammaVariate ? 1 : 0);
    },

    convolveEvents(events, dtSeconds, durationSeconds, gammaVariate = false) {
      const onsets = events.map((e) => e.onset);
      const amps = events.map((e) => e.amplitude ?? 1.0);
      return withF64Array(onsets, (onPtr, count) =>
        withF64Array(amps, (ampPtr) => {
          bridge.check(
            w.hemodynamics_hrf_convolve_events(
              onPtr,
              ampPtr,
              count,
              dtSeconds,
              durationSeconds,
              gammaVariate ? 1 : 0,
            ),
          );
          return readOut();
        }),
      );
    },

    convolveBlock(onsetSeconds, blockDurationSeconds, amplitude, dtSeconds, durationSeconds, gammaVariate = false) {
      bridge.check(
        w.hemodynamics_hrf_convolve_block(
          onsetSeconds,
          blockDurationSeconds,
          amplitude,
          dtSeconds,
          durationSeconds,
          gammaVariate ? 1 : 0,
        ),
      );
      return readOut();
    },

    deconvolve(observed, dtSeconds, lambda) {
      return withF64Array(observed, (ptr, len) => {
        bridge.check(w.hemodynamics_hrf_deconvolve(ptr, len, dtSeconds, lambda));
        return readOut();
      });
    },

    simulateBalloon(neuralSeries, dtSeconds, restingVolumeMl = 50.0, fieldStrengthT = 3.0) {
      return withF64Array(neuralSeries, (ptr, len) => {
        const n = bridge.check(
          w.hemodynamics_balloon_simulate(ptr, len, dtSeconds, restingVolumeMl, fieldStrengthT),
        );
        const flat = readOut();
        const flow = new Array(n);
        const volume = new Array(n);
        const deoxyHb = new Array(n);
        const bold = new Array(n);
        const deltaVolMl = new Array(n);
        for (let i = 0; i < n; i++) {
          const base = i * 5;
          flow[i] = flat[base];
          volume[i] = flat[base + 1];
          deoxyHb[i] = flat[base + 2];
          bold[i] = flat[base + 3];
          deltaVolMl[i] = flat[base + 4];
        }
        return { flow, volume, deoxyHb, bold, deltaVolMl };
      });
    },

    simulateWindkessel({
      resistance = 1.05,
      compliance = 1.5,
      impedance = 0.05,
      hrBpm = 72.0,
      strokeVolMl = 75.0,
      durationSeconds = 3.0,
      dtSeconds = 0.005,
    } = {}) {
      const n = bridge.check(
        w.hemodynamics_windkessel_simulate(
          resistance,
          compliance,
          impedance,
          hrBpm,
          strokeVolMl,
          durationSeconds,
          dtSeconds,
        ),
      );
      const flat = readOut();
      const arterialPressure = new Array(n);
      const compliancePressure = new Array(n);
      const inflow = new Array(n);
      for (let i = 0; i < n; i++) {
        const base = i * 3;
        arterialPressure[i] = flat[base];
        compliancePressure[i] = flat[base + 1];
        inflow[i] = flat[base + 2];
      }
      const m = Array.from(bridge.f64(w.hemodynamics_metrics_ptr(), 5));
      return {
        arterialPressure,
        compliancePressure,
        inflow,
        metrics: {
          systolic: m[0],
          diastolic: m[1],
          mean: m[2],
          pulsePressure: m[3],
          tau: m[4],
        },
      };
    },
  };
}
