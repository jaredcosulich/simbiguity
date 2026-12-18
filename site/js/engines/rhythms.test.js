import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  decodeCortexOutput,
  decodeFirefliesOutput,
  decodeKuramotoOutput,
  decodePairOutput,
  decodeWilsonCowanOutput,
  loadRhythms,
  rhythmsFromExports,
} from "./rhythms.js";
import { BridgeVersionError } from "./bridge.js";
import { firefliesMethods } from "./rhythms-fireflies.js";

describe("rhythmsDecoders", () => {
  // Decodes Kuramoto output buffer into order parameter, phases, frequencies, and history.
  it("decodes kuramoto buffer with finite and nan theoretical order", () => {
    const raw = [0.76, 0.4, 1.0, 0.7638, 2, 0.1, 0.2, 3.0, 3.4, 2, 0.0, 0.1, 14.0, 0.76];
    const out = decodeKuramotoOutput(raw);
    assert.equal(out.r, 0.76);
    assert.equal(out.criticalCoupling, 1.0);
    assert.equal(out.theoreticalOrder, 0.7638);
    assert.deepEqual(out.phases, [0.1, 0.2]);
    assert.deepEqual(out.frequencies, [3.0, 3.4]);
    assert.equal(out.history.length, 2);
    assert.equal(out.history[1].r, 0.76);

    const noTheory = decodeKuramotoOutput([0.2, 0.0, 1.0, Number.NaN, 0, 0]);
    assert.equal(noTheory.theoreticalOrder, null);
    assert.deepEqual(noTheory.phases, []);
  });

  // Decodes Adler pair output buffer for both locked and beating regimes.
  it("decodes pair buffer with locked phase and beat period", () => {
    const locked = decodePairOutput([
      1.0,
      0.5236,
      Number.NaN,
      10.5,
      10.0,
      0.5,
      1,
      18.0,
      10.5,
      10.0,
      0.5,
    ]);
    assert.equal(locked.isLocked, true);
    assert.equal(locked.lockedPhase, 0.5236);
    assert.equal(locked.beatPeriod, null);
    assert.equal(locked.history.length, 1);

    const beating = decodePairOutput([0.0, Number.NaN, 15.708, 4.0, 1.0, 3.0, 0]);
    assert.equal(beating.isLocked, false);
    assert.equal(beating.lockedPhase, null);
    assert.equal(beating.beatPeriod, 15.708);
  });

  // Decodes Jansen-Rit cortical column EEG trace, peak-to-peak amplitude, and PSD bins.
  it("decodes cortex buffer into trace and spectrum", () => {
    const raw = [10.7, 0.91, 2.0, 8.5, 5.25, 2, 0.0, 5.0, 0.01, 6.0, 2, 0.0, 0.0, 10.7, 14.0];
    const out = decodeCortexOutput(raw);
    assert.equal(out.peakFreqHz, 10.7);
    assert.equal(out.alphaBandShare, 0.91);
    assert.equal(out.peakToPeakMv, 6.5);
    assert.equal(out.trace.length, 2);
    assert.equal(out.spectrum.length, 2);
    assert.equal(out.spectrum[1].power, 14.0);
  });

  // Decodes Wilson-Cowan excitatory-inhibitory trace and amplitude.
  it("decodes wilson-cowan buffer into trajectory and amplitude", () => {
    const raw = [0.42, 0.28, 0.05, 0.55, 2, 0.0, 0.1, 0.05, 0.5, 0.42, 0.28];
    const out = decodeWilsonCowanOutput(raw);
    assert.equal(out.eFinal, 0.42);
    assert.equal(out.iFinal, 0.28);
    assert.ok(Math.abs(out.amplitude - 0.5) < 1e-12);
    assert.equal(out.trace.length, 2);
  });

  // Decodes fireflies swarm output buffer with torch phase handling and rejects short buffers.
  it("decodes fireflies buffer with fireflies history and torch state", () => {
    const raw = [
      42.3,
      0.995,
      0.4,
      0.82,
      0.25,
      0.9,
      60.0,
      2,
      -5.0,
      1.0,
      2.0,
      0.1,
      0.95,
      0.82,
      5.0,
      1.5,
      -3.0,
      0.12,
      0.9,
      0.83,
      2,
      0.0,
      0.1,
      0.05,
      1.0,
      42.3,
      0.995,
      1.0,
      0.82,
    ];
    const out = decodeFirefliesOutput(raw);
    assert.equal(out.time, 42.3);
    assert.equal(out.r, 0.995);
    assert.equal(out.meanFreqHz, 0.82);
    assert.equal(out.torchPhase, 0.25);
    assert.equal(out.torchFlash, 0.9);
    assert.equal(out.fieldSize, 60.0);
    assert.equal(out.fireflies.length, 2);
    assert.equal(out.fireflies[0].x, -5.0);
    assert.equal(out.history.length, 2);
    assert.equal(out.history[1].flashFraction, 1.0);

    const noTorch = decodeFirefliesOutput([1.0, 0.5, 0.0, 1.0, Number.NaN, 0.0, 60.0, 0, 0]);
    assert.equal(noTorch.torchPhase, null);
    assert.deepEqual(noTorch.fireflies, []);
    assert.throws(() => decodeFirefliesOutput([1, 2]), RangeError);
  });
});

describe("rhythmsFromExports", () => {
  // Wraps verified WASM exports and routes all eval and live API calls cleanly.
  it("validates abi exports and invokes every bridge entry point", () => {
    assert.equal(ENGINE, "rhythms");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("rhythms_abi_version"));

    const mem = new WebAssembly.Memory({ initial: 1 });
    let outLen = 0;
    const writeOut = (vals) => {
      const view = new Float64Array(mem.buffer, 64, vals.length);
      view.set(vals);
      outLen = vals.length;
      return vals.length;
    };

    const exports = {
      memory: mem,
      rhythms_abi_version: () => ABI_VERSION,
      rhythms_last_error_ptr: () => 0,
      rhythms_last_error_len: () => 0,
      rhythms_out_ptr: () => 64,
      rhythms_out_len: () => outLen,
      rhythms_kuramoto_eval: () => writeOut([0.75, 0.1, 1.0, 0.76, 1, 0.1, 3.2, 1, 0.0, 0.75]),
      rhythms_kuramoto_live_init: () => writeOut([0.2, 0.0, 1.0, 0.76, 1, 0.0, 3.2, 1, 0.0, 0.2]),
      rhythms_kuramoto_live_step: () => writeOut([0.4, 0.1, 1.0, 0.76, 1, 0.1, 3.2, 1, 0.04, 0.4]),
      rhythms_pair_eval: () => writeOut([1.0, 0.5236, Number.NaN, 1.5, 1.0, 0.5, 1, 1.0, 1.5, 1.0, 0.5]),
      rhythms_pair_live_init: () => writeOut([1.0, 0.5236, Number.NaN, 0.9, 0.0, 0.9, 1, 0.0, 0.9, 0.0, 0.9]),
      rhythms_pair_live_step: () => writeOut([1.0, 0.5236, Number.NaN, 1.0, 0.1, 0.9, 1, 0.02, 1.0, 0.1, 0.9]),
      rhythms_cortex_eval: () => writeOut([10.5, 0.85, 2.0, 8.0, 5.0, 1, 0.0, 5.0, 1, 10.5, 9.0]),
      rhythms_wilson_cowan_eval: () => writeOut([0.3, 0.2, 0.1, 0.4, 1, 0.5, 0.3, 0.2]),
      rhythms_fireflies_eval: () =>
        writeOut([40.0, 0.99, 0.1, 1.0, Number.NaN, 0.0, 60.0, 1, 0, 1, 0, 0.2, 0.8, 1.0, 1, 40.0, 0.99, 1.0, 1.0]),
      rhythms_fireflies_live_init: () =>
        writeOut([0.0, 0.1, 0.0, 1.0, Number.NaN, 0.0, 60.0, 1, 0, 1, 0, 0.1, 0.0, 1.0, 1, 0.0, 0.1, 0.0, 1.0]),
      rhythms_fireflies_live_step: () =>
        writeOut([0.04, 0.2, 0.0, 0.98, 0.1, 0.5, 60.0, 1, 0, 1, 0, 0.2, 0.5, 0.98, 1, 0.04, 0.2, 0.5, 0.98]),
      rhythms_fireflies_torch_pulse: () =>
        writeOut([0.06, 0.6, 0.0, 0.95, 0.0, 1.0, 60.0, 1, 0, 1, 0, 0.0, 1.0, 0.95, 1, 0.06, 0.6, 1.0, 0.95]),
      rhythms_fingerprint: () => 1n,
      rhythms_det_probe: () => 1n,
      rhythms_det_replay: () => 1n,
    };

    const api = rhythmsFromExports(exports);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.equal(api.abiVersion, 1);
    assert.equal(api.evalKuramoto().r, 0.75);
    assert.equal(api.initLiveKuramoto().r, 0.2);
    assert.equal(api.stepLiveKuramoto().r, 0.4);
    assert.equal(api.evalPair().isLocked, true);
    assert.equal(api.initLivePair().phi, 0.9);
    assert.equal(api.stepLivePair().phi, 0.9);
    assert.equal(api.evalCortex().peakFreqHz, 10.5);
    assert.equal(api.evalWilsonCowan().eFinal, 0.3);
    assert.equal(api.evalFireflies().r, 0.99);
    assert.equal(api.initLiveFireflies().time, 0.0);
    assert.equal(api.stepLiveFireflies({ torchEnabled: true }).torchPhase, 0.1);
    assert.equal(api.pulseFirefliesTorch().torchFlash, 1.0);

    const direct = firefliesMethods(
      { exports, check: (code) => code },
      () => Array.from(new Float64Array(mem.buffer, 64, outLen)),
    );
    assert.equal(direct.evalFireflies({ n: 10 }).r, 0.99);
    assert.equal(direct.pulseFirefliesTorch({ strength: 0.2 }).torchFlash, 1.0);
  });

  // Verifies loadRhythms rejects non-bridge WASM bytes with BridgeVersionError.
  it("rejects non-bridge wasm bytes via loadRhythms", async () => {
    const emptyWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    await assert.rejects(() => loadRhythms(emptyWasm, { simd: false }), BridgeVersionError);
  });
});
