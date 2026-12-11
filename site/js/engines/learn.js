// learn.js — browser API for simbiguity-learn-wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import {
  decodeMaskedRestore,
  decodeOverfitSweep,
  decodeProbeCompare,
  decodeScalingLaw,
} from "./learn-decode.js";

/** Export prefix of the learn bridge. */
export const ENGINE = "learn";

/** Browser ABI version spoken by this module (`learn_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of `simbiguity_learn_wasm.wasm`, checked at load time. */
export const EXPORTS = Object.freeze([
  "learn_abi_version",
  "learn_last_error_len",
  "learn_last_error_ptr",
  "learn_masked_restore",
  "learn_metrics_ptr",
  "learn_out_len",
  "learn_out_ptr",
  "learn_overfit_sweep",
  "learn_probe_compare",
  "learn_scaling_law",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the learn WASM bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [source]
 */
export async function loadLearn(
  source = new URL("../../pkg/simbiguity_learn_wasm.wasm", import.meta.url),
) {
  return learnApi(await loadBridge(source, SPEC));
}

/** Wraps already-instantiated exports after ABI checks. */
export function learnFromExports(exports) {
  return learnApi(bridgeFromExports(exports, SPEC));
}

function learnApi(bridge) {
  const w = bridge.exports;

  function readOut() {
    const ptr = w.learn_out_ptr();
    const len = w.learn_out_len();
    return len > 0 ? Array.from(bridge.f64(ptr, len)) : [];
  }

  function readMetrics() {
    return Array.from(bridge.f64(w.learn_metrics_ptr(), 10));
  }

  return {
    bridge,

    compareProbes({ taskMode = 0, noise = 0.45, seed = 42 } = {}) {
      bridge.check(w.learn_probe_compare(taskMode | 0, noise, seed >>> 0));
      return decodeProbeCompare(readOut(), readMetrics());
    },

    sweepOverfitting({ features = 50, nTrain = 20, l2 = 0.0, seed = 42 } = {}) {
      bridge.check(w.learn_overfit_sweep(features | 0, nTrain | 0, l2, seed >>> 0));
      return decodeOverfitSweep(readOut(), readMetrics());
    },

    restoreMasked({ maskRatio = 0.75, rvqLevels = 4, noise = 0.15, seed = 42 } = {}) {
      bridge.check(w.learn_masked_restore(maskRatio, rvqLevels | 0, noise, seed >>> 0));
      return decodeMaskedRestore(readOut(), readMetrics());
    },

    fitScalingLaw({ noise = 0.25, seed = 42 } = {}) {
      bridge.check(w.learn_scaling_law(noise, seed >>> 0));
      return decodeScalingLaw(readOut(), readMetrics());
    },
  };
}
