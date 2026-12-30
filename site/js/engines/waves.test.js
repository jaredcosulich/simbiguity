import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  WavesError,
  loadWaves,
  play,
  wavesFromExports,
} from "./waves.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.waves_abi_version = () => version;
  w.waves_string_new = () => 1;
  w.waves_sample_rate = () => 44100;
  return Object.assign(w, overrides);
}

describe("wavesFromExports", () => {
  // Validates ABI metadata, companion re-exports, and Waves wrapper construction over fake exports.
  it("checks ABI contract and wraps exports in Waves", () => {
    assert.equal(ENGINE, "waves");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("waves_abi_version"));
    assert.equal(typeof play, "function");
    assert.equal(typeof WavesError, "function");

    const api = wavesFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "waves");
    assert.equal(api.bridge.abiVersion, 1);
    assert.equal(api.isWorker, false);
    assert.equal(api.threads, 1);
    const stringInst = api.waves.string({ length: 0.65, waveSpeed: 143 });
    assert.equal(stringInst.handle, 1);
    stringInst.free();
  });

  // Rejects mismatched ABI version with BridgeVersionError before wrapping Waves.
  it("refuses an unsupported waves ABI version", () => {
    assert.throws(() => wavesFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadWaves", () => {
  // Rejects an empty WebAssembly module lacking waves_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a waves bridge", async () => {
    await assert.rejects(() => loadWaves(EMPTY_WASM), BridgeVersionError);
  });
});
