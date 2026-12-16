import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ABI_VERSION, ENGINE, EXPORTS, learnFromExports } from "./learn.js";

describe("learnFromExports", () => {
  // Wraps synthetic WASM exports, validates ABI version, and decodes all four experiment calls.
  it("wraps mock wasm exports and dispatches all four experiments", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    const f64 = new Float64Array(memory.buffer);
    const outPtr = 64;
    const metricsPtr = 4096;
    let outLen = 0;

    const writeBuf = (out, metrics) => {
      outLen = out.length;
      for (let i = 0; i < out.length; i++) f64[outPtr / 8 + i] = out[i];
      for (let i = 0; i < metrics.length; i++) f64[metricsPtr / 8 + i] = metrics[i];
    };

    const exports = {
      memory,
      learn_abi_version: () => ABI_VERSION,
      learn_last_error_ptr: () => 0,
      learn_last_error_len: () => 0,
      learn_out_ptr: () => outPtr,
      learn_out_len: () => outLen,
      learn_metrics_ptr: () => metricsPtr,
      learn_probe_compare: () => {
        writeBuf(
          [1, 1.0, 0.5, 0.2, 0.8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
          [0.9, 0.5, 0.99, 0.98, 0.25, 1, 2, 1, 1, 0.8],
        );
        return 1;
      },
      learn_overfit_sweep: () => {
        writeBuf([2, 0.8, 0.7, 0.5, -0.5], [2, 20, 0.8, 0.7, 0.5, 0.0, 1, 0, 0, 0]);
        return 1;
      },
      learn_masked_restore: () => {
        writeBuf([1, 2, 0, 1, 1, 0, 1, 1.9, 0.2], [0.5, 0.9, 0.01, 1, 2, 1, 0.2, 0.2, 1, 2]);
        return 2;
      },
      learn_scaling_law: () => {
        writeBuf([30, 0.9, 0.7, 0.88, 120, 0.5, 0.9, 0.51], [2.0, -0.3, 0.99, 0.5, 0.9, 0.9, 2, 0, 0, 0]);
        return 2;
      },
      learn_fingerprint: () => 1n,
      learn_det_probe: () => 1n,
      learn_det_replay: () => 1n,
    };

    const api = learnFromExports(exports);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(EXPORTS.length, 13);

    assert.equal(api.compareProbes().metrics.attentiveTestAcc, 0.98);
    assert.equal(api.sweepOverfitting().metrics.selectedFeatures, 2);
    assert.equal(api.restoreMasked().metrics.maskedR2, 0.9);
    assert.equal(api.fitScalingLaw().metrics.exponent, -0.3);
  });
});
