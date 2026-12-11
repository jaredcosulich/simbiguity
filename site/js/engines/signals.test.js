import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  decodeAliasOutput,
  decodeEpochsOutput,
  decodeFilterOutput,
  decodeSyncOutput,
  loadSignals,
  signalsFromExports,
} from "./signals.js";
import { BridgeVersionError } from "./bridge.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeSignalsExports(version = ABI_VERSION, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const exports = { memory };
  for (const name of EXPORTS) exports[name] = () => 0;
  exports.signals_abi_version = () => version;
  return Object.assign(exports, overrides);
}

describe("decodeFilterOutput", () => {
  // Decodes filter summary metrics, three traces, and raw plus filtered Welch PSDs.
  it("decodes summary traces and Welch PSD arrays", () => {
    const buf = new Float64Array([
      2, 3, 200, 50, 10, 0.5, 0.48, 1.2, 0.002, 0.25, 0.96, 2.5, 0.52, 0.001,
      0.1, 0.2, 0.3, 0.4, 0.11, 0.19,
      0, 10, 50, 0.01, 0.5, 1.2, 0.01, 0.48, 0.001,
    ]);
    const out = decodeFilterOutput(buf);
    assert.equal(out.summary.nTrace, 2);
    assert.equal(out.summary.nBins, 3);
    assert.equal(out.summary.filteredPeakHz, 10);
    assert.equal(out.summary.corrFiltered, 0.96);
    assert.deepEqual(Array.from(out.clean), [0.1, 0.2]);
    assert.deepEqual(Array.from(out.raw), [0.3, 0.4]);
    assert.deepEqual(Array.from(out.filtered), [0.11, 0.19]);
    assert.deepEqual(Array.from(out.psdFreqs), [0, 10, 50]);
    assert.deepEqual(Array.from(out.filteredPsd), [0.01, 0.48, 0.001]);
  });
});

describe("decodeAliasOutput", () => {
  // Decodes aliasing summary, continuous waves, interleaved sample dots, and PSD.
  it("decodes alias summary dense waves dots and spectrum", () => {
    const buf = new Float64Array([
      2, 2, 2, 130, 200, 100, 70, 70,
      0, 1, 0, -1,
      0, 0, 0.005, -0.8,
      0, 70, 0.01, 0.5,
    ]);
    const out = decodeAliasOutput(buf);
    assert.equal(out.summary.toneHz, 130);
    assert.equal(out.summary.nyquistHz, 100);
    assert.equal(out.summary.aliasHz, 70);
    assert.deepEqual(Array.from(out.denseTrue), [0, 1]);
    assert.deepEqual(Array.from(out.denseGhost), [0, -1]);
    assert.deepEqual(out.dots, [{ t: 0, y: 0 }, { t: 0.005, y: -0.8 }]);
    assert.deepEqual(Array.from(out.psdPower), [0.01, 0.5]);
  });
});

describe("decodeEpochsOutput", () => {
  // Decodes trial-averaging summary, four epoch traces, and the root-N curve triplets.
  it("decodes epoch traces and root-N noise curve", () => {
    const buf = new Float64Array([
      2, 1, 100, 2.0, 1.98, 0.62, 0.20, 0.20, 0.5, 5.0,
      0, 1, 0.5, 2.5, 0.1, 1.2, 0.02, 1.01,
      1, 1.98, 2.0,
      100, 0.20, 0.20,
    ]);
    const out = decodeEpochsOutput(buf);
    assert.equal(out.summary.epochLen, 2);
    assert.equal(out.summary.numTrials, 100);
    assert.deepEqual(Array.from(out.trueErp), [0, 1]);
    assert.deepEqual(Array.from(out.avgN), [0.02, 1.01]);
    assert.deepEqual(out.curve, [
      { k: 1, measuredRms: 1.98, theoreticalRms: 2.0 },
      { k: 100, measuredRms: 0.20, theoreticalRms: 0.20 },
    ]);
  });
});

describe("decodeSyncOutput", () => {
  // Decodes PLV summary, signal traces, phase differences, coherence, and cross-correlation.
  it("decodes sync metrics traces phases coherence and xcorr", () => {
    const buf = new Float64Array([
      2, 2, 2, 2, 0.99, 0.98, 0.95, 5, 45, 200,
      0, 1, 0.5, 0.8,
      0.7, 0.8,
      0, 10, 0.1, 0.98,
      -5, 0.4, 5, 0.95,
    ]);
    const out = decodeSyncOutput(buf);
    assert.equal(out.summary.plv, 0.99);
    assert.equal(out.summary.meanDphiDeg, 45);
    assert.deepEqual(Array.from(out.traceA), [0, 1]);
    assert.deepEqual(Array.from(out.dphis), [0.7, 0.8]);
    assert.deepEqual(out.xcorr, [{ lagMs: -5, r: 0.4 }, { lagMs: 5, r: 0.95 }]);
  });
});

describe("signalsFromExports", () => {
  // Verifies bridge identity and ABI version check on valid exports.
  it("accepts matching ABI version and exposes engine metadata", () => {
    const api = signalsFromExports(fakeSignalsExports(ABI_VERSION));
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
  });

  // Refuses an incompatible ABI version with BridgeVersionError.
  it("refuses unsupported ABI version", () => {
    assert.throws(
      () => signalsFromExports(fakeSignalsExports(ABI_VERSION + 1)),
      (err) => err instanceof BridgeVersionError,
    );
  });

  // Propagates WASM lastError text when an evaluation returns zero.
  it("throws wasm error message when eval fails", () => {
    const msg = new TextEncoder().encode("invalid cutoff");
    const w = fakeSignalsExports(ABI_VERSION, {
      signals_filter_eval: () => 0,
      signals_last_error_ptr: () => 16,
      signals_last_error_len: () => msg.length,
    });
    new Uint8Array(w.memory.buffer, 16, msg.length).set(msg);
    const api = signalsFromExports(w);
    assert.throws(() => api.evalFilter(), /invalid cutoff/);
  });

  // Reads float64 output from WASM linear memory on successful evalAlias call.
  it("reads packed float64 output from linear memory", () => {
    const payload = new Float64Array([1, 1, 1, 130, 200, 100, 70, 70, 0, 0, 0, 0, 70, 0.5]);
    const w = fakeSignalsExports(ABI_VERSION, {
      signals_alias_eval: () => 1,
      signals_out_ptr: () => 64,
      signals_out_len: () => payload.length,
    });
    new Float64Array(w.memory.buffer, 64, payload.length).set(payload);
    const api = signalsFromExports(w);
    const res = api.evalAlias({ toneHz: 130, rateHz: 200 });
    assert.equal(res.summary.aliasHz, 70);
  });
});

describe("loadSignals", () => {
  // Rejects an empty WebAssembly module that lacks signals_abi_version.
  it("refuses an empty wasm binary without bridge exports", async () => {
    await assert.rejects(loadSignals(EMPTY_WASM), BridgeVersionError);
  });
});
