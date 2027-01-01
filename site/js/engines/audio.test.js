import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  AudioBridgeError,
  BANDS_HZ,
  ENGINE,
  EXPORTS,
  audioFromExports,
  loadAudio,
} from "./audio.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const enc = new TextEncoder();
  const idBytes = enc.encode("brick");
  new Uint8Array(memory.buffer).set(idBytes, 64);
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.audio_abi_version = () => version;
  w.audio_material_count = () => 1;
  w.audio_material_id_ptr = () => 64;
  w.audio_material_id_len = () => idBytes.length;
  w.audio_sample_rate = () => 44100;
  return Object.assign(w, overrides);
}

describe("audioFromExports", () => {
  // Validates ABI metadata, companion re-exports, and AcousticsBridge wrapping over fake exports.
  it("checks ABI contract and wraps exports in AcousticsBridge", () => {
    assert.equal(ENGINE, "audio");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("audio_abi_version"));
    assert.deepEqual(BANDS_HZ, [125, 250, 500, 1000, 2000, 4000]);
    assert.equal(typeof AudioBridgeError, "function");

    const api = audioFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "audio");
    assert.equal(api.bridge.abiVersion, 1);
    assert.deepEqual(api.acoustics.materials(), ["brick"]);
    assert.equal(api.acoustics.sampleRate(), 44100);
  });

  // Rejects mismatched ABI version with BridgeVersionError before exposing acoustics.
  it("refuses an unsupported audio ABI version", () => {
    assert.throws(() => audioFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadAudio", () => {
  // Rejects an empty WebAssembly module lacking audio_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not an audio bridge", async () => {
    await assert.rejects(() => loadAudio(EMPTY_WASM), BridgeVersionError);
  });
});
