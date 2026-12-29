import assert from "node:assert/strict";
import { test } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  ciphersFromExports,
  loadCiphers,
  readCiphersF64Output,
  readCiphersOutput,
  withCiphersString,
} from "./ciphers.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function makeFakeCiphersExports(overrides = {}) {
  const mem = new ArrayBuffer(4096);
  let nextPtr = 64;
  const allocated = [];
  const freed = [];
  let outPtr = 1024;
  let outLen = 0;

  const setOutput = (text) => {
    const bytes = new TextEncoder().encode(text);
    new Uint8Array(mem, outPtr, bytes.length).set(bytes);
    outLen = bytes.length;
  };

  const setF64Output = (values, offset = 1024) => {
    outPtr = offset;
    const view = new DataView(mem, outPtr, values.length * 8);
    for (let i = 0; i < values.length; i++) {
      view.setFloat64(i * 8, values[i], true);
    }
    outLen = values.length * 8;
  };

  const w = {
    memory: { buffer: mem },
    ciphers_abi_version: () => ABI_VERSION,
    ciphers_alloc: (len) => {
      const ptr = nextPtr;
      nextPtr += Math.max(8, len);
      allocated.push([ptr, len]);
      return ptr;
    },
    ciphers_free: (ptr, len) => {
      freed.push([ptr, len]);
    },
    ciphers_out_ptr: () => outPtr,
    ciphers_out_len: () => outLen,
    ciphers_fits_ptr: () => 2048,
    ciphers_encipher_shift: () => { setOutput("KHOOR"); },
    ciphers_decipher_shift: () => { setOutput("HELLO"); },
    ciphers_encipher_keyword: (_p, _l, _kp, kl) => {
      if (kl === 0) return 0;
      setOutput("RIJVS");
      return 1;
    },
    ciphers_decipher_keyword: (_p, _l, _kp, kl) => {
      if (kl === 0) return 0;
      setOutput("HELLO");
      return 1;
    },
    ciphers_english_fit: () => 0.87,
    ciphers_letter_frequencies: () => { setF64Output([0.5, 0.5]); },
    ciphers_english_frequencies: () => { setF64Output([0.08167, 0.01492]); },
    ciphers_index_of_coincidence: () => 0.066,
    ciphers_estimate_key_length: () => 5,
    ciphers_recover_key: (_p, len) => {
      if (len === 0) return 0;
      setOutput("KEY");
      return 1;
    },
    ciphers_column_fit: (_p, _l, _kp, kl) => {
      if (kl === 0) return 0;
      new Float64Array(mem, 2048, 2).set([0.9, 0.8]);
      return 2;
    },
    ciphers_fingerprint: () => 1n,
    ciphers_det_probe: () => 1n,
    ciphers_det_replay: () => 1n,
  };
  for (const name of EXPORTS) {
    if (typeof w[name] !== "function") w[name] = () => 0;
  }
  return { w: Object.assign(w, overrides), allocated, freed, setOutput, setF64Output };
}

// Verifies loadCiphers is defined as a function export on the ciphers engine wrapper.
test("loadCiphers is defined", () => {
  assert.equal(typeof loadCiphers, "function");
});

// Verifies withCiphersString writes UTF-8 bytes into WASM memory and always frees even if fn throws.
test("withCiphersString allocates writes and frees even on error", () => {
  const { w, allocated, freed } = makeFakeCiphersExports();
  let observed = "";
  const result = withCiphersString(w, "abc", (ptr, len) => {
    observed = new TextDecoder().decode(new Uint8Array(w.memory.buffer, ptr, len));
    return len;
  });
  assert.equal(observed, "abc");
  assert.equal(result, 3);
  assert.deepEqual(freed, allocated);

  assert.throws(() => {
    withCiphersString(w, "boom", () => { throw new Error("trap"); });
  }, /trap/);
  assert.equal(freed.length, 2);
});

// Verifies readCiphersOutput decodes output strings and returns empty string when length is zero.
test("readCiphersOutput decodes empty and non-empty output buffers", () => {
  const { w, setOutput } = makeFakeCiphersExports();
  assert.equal(readCiphersOutput(w), "");
  setOutput("PLAIN");
  assert.equal(readCiphersOutput(w), "PLAIN");
});

// Verifies readCiphersF64Output decodes empty, aligned, and unaligned little-endian f64 buffers.
test("readCiphersF64Output decodes empty aligned and unaligned buffers", () => {
  const { w, setF64Output } = makeFakeCiphersExports();
  assert.deepEqual(readCiphersF64Output(w), []);

  setF64Output([0.08167, 0.12702, 0.0], 1024);
  assert.deepEqual(readCiphersF64Output(w), [0.08167, 0.12702, 0.0]);

  // Unaligned byte offset (not a multiple of 8) must still decode cleanly via DataView.
  setF64Output([2 / 3, 1 / 3], 1027);
  assert.deepEqual(readCiphersF64Output(w), [2 / 3, 1 / 3]);
});

// Verifies ciphersFromExports binds bridge.exports (not undefined wasm), exposes bridge, and runs all cipher calls.
test("ciphersFromExports exposes bridge and exercises all cipher methods and errors", () => {
  const { w, allocated, freed } = makeFakeCiphersExports();
  const api = ciphersFromExports(w);
  assert.equal(api.bridge.engine, ENGINE);
  assert.equal(api.bridge.abiVersion, ABI_VERSION);

  assert.equal(api.encipher_shift("HELLO", 3), "KHOOR");
  assert.equal(api.decipher_shift("KHOOR", 3), "HELLO");
  assert.equal(api.encipher_keyword("HELLO", "KEY"), "RIJVS");
  assert.equal(api.decipher_keyword("RIJVS", "KEY"), "HELLO");
  assert.equal(api.english_fit("HELLO"), 0.87);
  assert.deepEqual(api.letterFrequencies("AB"), [0.5, 0.5]);
  assert.deepEqual(api.englishFrequencies(), [0.08167, 0.01492]);
  assert.equal(api.index_of_coincidence("HELLO"), 0.066);
  assert.equal(api.estimate_key_length("HELLO"), 5);
  assert.equal(api.recover_key("RIJVS"), "KEY");
  assert.deepEqual(api.column_fit("RIJVS", "KEY"), [0.9, 0.8]);

  assert.throws(() => api.encipher_keyword("HELLO", ""), /CipherError/);
  assert.throws(() => api.decipher_keyword("RIJVS", ""), /CipherError/);
  assert.throws(() => api.recover_key(""), /CipherError/);
  assert.throws(() => api.column_fit("RIJVS", ""), /CipherError/);

  assert.equal(freed.length, allocated.length);
});

// Verifies loadCiphers rejects non-bridge WASM bytes with BridgeVersionError.
test("loadCiphers rejects non-bridge wasm bytes", async () => {
  await assert.rejects(() => loadCiphers(EMPTY_WASM, { simd: false }), BridgeVersionError);
});
