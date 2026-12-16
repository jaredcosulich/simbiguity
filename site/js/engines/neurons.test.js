import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ABI_VERSION, ENGINE, EXPORTS, neuronsFromExports } from "./neurons.js";

function makeFakeNeuronsExports() {
  const buf = new ArrayBuffer(4096);
  const f64 = new Float64Array(buf);
  const outOffset = 64; // byte offset -> f64 index 8
  const metOffset = 2048; // byte offset -> f64 index 256
  let outLen = 0;

  const w = {
    memory: { buffer: buf },
    neurons_abi_version: () => ABI_VERSION,
    neurons_last_error_ptr: () => 0,
    neurons_last_error_len: () => 0,
    neurons_alloc_f64: () => 0,
    neurons_free_f64: () => {},
    neurons_out_ptr: () => outOffset,
    neurons_out_len: () => outLen,
    neurons_metrics_ptr: () => metOffset,
    neurons_hh_simulate: () => {
      outLen = 12;
      f64.set([0, -65, 0.05, 0.6, 0.32, 0, 1, 35, 0.9, 0.4, 0.4, 15], outOffset / 8);
      f64.set([-65, 35, -75, 1, 2.5, -1, 1.0, 0], metOffset / 8);
      return 2;
    },
    neurons_lif_fi_curve: () => {
      outLen = 6;
      f64.set([1.0, 0.0, 0.0, 2.0, 72.13, 72.13], outOffset / 8);
      f64.set([1.5, 72.13, 1.0, 72.13, 0, 0, 0, 0], metOffset / 8);
      return 2;
    },
    neurons_axon_propagate: () => {
      // 2 compartments, 2 frames
      outLen = 2 + 2 + 2 + 4 + 4;
      f64.set(
        [
          0.5, 1.5, // positions
          1, 1, // isActive
          0, 1, // frameTimes
          -65, -65, 30, -60, // voltages
          -65, -65, 30, -60, // elecA, elecB
        ],
        outOffset / 8,
      );
      f64.set([2, 2, 0, 1, 0.5, 1.0, 18.8, 2.0], metOffset / 8);
      return 2;
    },
    neurons_axon_helmholtz: () => {
      outLen = 6;
      f64.set([0, -65, -65, 2, 30, -65], outOffset / 8);
      f64.set([20, 1.5, 2.56, 1.06, 18.8, 30, 10, 50], metOffset / 8);
      return 2;
    },
    neurons_network_oscillator: () => {
      outLen = 10;
      f64.set([0, -58, -65, 0, 0, 5, 30, -75, 2.0, 0.1], outOffset / 8);
      f64.set([4, 4, 7, 18.5, 0, 0, 0, 0], metOffset / 8);
      return 2;
    },
    neurons_fingerprint: () => 1n,
    neurons_det_probe: () => 1n,
    neurons_det_replay: () => 1n,
  };
  return w;
}

describe("neurons browser wrapper", () => {
  // Decodes HH traces, LIF f-I curve, axon spacetime matrices, Helmholtz timing, and oscillator traces.
  it("decodes all neurons bridge calls cleanly from flat f64 buffers", () => {
    const api = neuronsFromExports(makeFakeNeuronsExports());
    assert.equal(api.bridge.engine, ENGINE);
    assert.ok(EXPORTS.includes("neurons_hh_simulate"));

    const hh = api.simulateHh();
    assert.equal(hh.vMv.length, 2);
    assert.equal(hh.metrics.peakMv, 35);
    assert.equal(hh.metrics.secondSpikeMs, null);

    const fi = api.simulateLifFiCurve();
    assert.equal(fi.metrics.rheobaseNa, 1.5);
    assert.equal(fi.analyticHz[1], 72.13);

    const ax = api.propagateAxon();
    assert.equal(ax.positionsMm.length, 2);
    assert.equal(ax.voltageMatrix.length, 2);
    assert.equal(ax.metrics.velocityMPerS, 18.8);

    const helm = api.runHelmholtz();
    assert.equal(helm.metrics.velocityMPerS, 18.8);
    assert.equal(helm.nearTraceMv.length, 2);

    const osc = api.simulateOscillator();
    assert.equal(osc.metrics.alternations, 7);
    assert.equal(osc.vAMv.length, 2);
  });
});
