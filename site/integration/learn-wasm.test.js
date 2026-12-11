import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { ABI_VERSION, ENGINE, EXPORTS, loadLearn } from "../js/engines/learn.js";

const WASM_PATH = new URL("../pkg/simbiguity_learn_wasm.wasm", import.meta.url);

describe("loadLearn", () => {
  // Loads the compiled learn WASM artifact and verifies ABI version and exports.
  it("loads compiled wasm and exposes expected abi version", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadLearn(bytes);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("learn_probe_compare"));
    assert.ok(EXPORTS.includes("learn_scaling_law"));
  });

  // Runs both probe modes and verifies attentive probe beats mean pooling on local tokens.
  it("compares linear and attentive probes across clean and local-token modes", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadLearn(bytes);

    const clean = api.compareProbes({ taskMode: 0, noise: 0.45, seed: 42 });
    assert.ok(clean.metrics.linearTestAcc >= 0.9, `clean linear ${clean.metrics.linearTestAcc}`);
    assert.ok(clean.metrics.attentiveTestAcc >= 0.9, `clean attentive ${clean.metrics.attentiveTestAcc}`);

    const local = api.compareProbes({ taskMode: 1, noise: 0.45, seed: 42 });
    assert.ok(local.metrics.attentiveTestAcc >= 0.9, `local attentive ${local.metrics.attentiveTestAcc}`);
    assert.ok(local.metrics.linearTestAcc <= 0.65, `local linear ${local.metrics.linearTestAcc}`);
    assert.equal(local.metrics.peakAttentionToken, local.metrics.trueEventToken);
  });

  // Runs overfitting sweep, 75% masked reconstruction + RVQ, and power-law scaling via WASM.
  it("runs overfitting masked restoration rvq and scaling law deterministically", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadLearn(bytes);

    const overfit = api.sweepOverfitting({ features: 50, nTrain: 20, l2: 0.0, seed: 42 });
    assert.equal(overfit.metrics.selectedTrainAcc, 1.0);
    assert.ok(overfit.metrics.selectedTestAcc <= 0.68, `test acc ${overfit.metrics.selectedTestAcc}`);

    const masked = api.restoreMasked({ maskRatio: 0.75, rvqLevels: 4, noise: 0.15, seed: 42 });
    assert.ok(masked.metrics.maskedR2 >= 0.7, `masked R2 ${masked.metrics.maskedR2}`);
    assert.equal(masked.metrics.hiddenCount, 72);
    for (let i = 0; i < masked.rvqMses.length - 1; i++) {
      assert.ok(masked.rvqMses[i + 1] < masked.rvqMses[i], "RVQ MSE must strictly drop");
    }

    const s1 = api.fitScalingLaw({ noise: 0.25, seed: 42 });
    const s2 = api.fitScalingLaw({ noise: 0.25, seed: 42 });
    assert.deepEqual(s1, s2);
    assert.ok(s1.metrics.exponent < 0, `exponent ${s1.metrics.exponent}`);
    assert.ok(s1.metrics.rSquared >= 0.7, `R2 ${s1.metrics.rSquared}`);
  });
});
