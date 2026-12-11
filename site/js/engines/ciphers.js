import { loadBridge } from "./bridge.js";

export const ENGINE = "ciphers";
export const EXPORT_PREFIX = "ciphers_";
export const ABI_VERSION = 1;

export const EXPORTS = Object.freeze([
  "ciphers_abi_version",
  "ciphers_alloc",
  "ciphers_free",
  "ciphers_out_ptr",
  "ciphers_out_len",
  "ciphers_encipher_shift",
  "ciphers_decipher_shift",
  "ciphers_encipher_keyword",
  "ciphers_decipher_keyword",
  "ciphers_english_fit",
  "ciphers_index_of_coincidence",
  "ciphers_estimate_key_length",
  "ciphers_recover_key",
  "ciphers_fits_ptr",
  "ciphers_column_fit",
]);

let theEncoder = new TextEncoder();
let theDecoder = new TextDecoder();

export async function loadCiphers(url = new URL("../../pkg/simbiguity_ciphers_wasm.wasm", import.meta.url)) {
  const { wasm } = await loadBridge(url, { engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });
  
  function passString(text) {
    const bytes = theEncoder.encode(text);
    const ptr = wasm.ciphers_alloc(bytes.length);
    new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
    return { ptr, len: bytes.length };
  }

  function readOutputString() {
    const ptr = wasm.ciphers_out_ptr();
    const len = wasm.ciphers_out_len();
    if (len === 0) return "";
    return theDecoder.decode(new Uint8Array(wasm.memory.buffer, ptr, len));
  }

  return {
    encipher_shift(text, shift) {
      const { ptr, len } = passString(text);
      wasm.ciphers_encipher_shift(ptr, len, shift);
      wasm.ciphers_free(ptr, len);
      return readOutputString();
    },
    decipher_shift(text, shift) {
      const { ptr, len } = passString(text);
      wasm.ciphers_decipher_shift(ptr, len, shift);
      wasm.ciphers_free(ptr, len);
      return readOutputString();
    },
    encipher_keyword(text, key) {
      const t = passString(text);
      const k = passString(key);
      const ok = wasm.ciphers_encipher_keyword(t.ptr, t.len, k.ptr, k.len);
      wasm.ciphers_free(t.ptr, t.len);
      wasm.ciphers_free(k.ptr, k.len);
      if (ok === 0) throw new Error("CipherError");
      return readOutputString();
    },
    decipher_keyword(text, key) {
      const t = passString(text);
      const k = passString(key);
      const ok = wasm.ciphers_decipher_keyword(t.ptr, t.len, k.ptr, k.len);
      wasm.ciphers_free(t.ptr, t.len);
      wasm.ciphers_free(k.ptr, k.len);
      if (ok === 0) throw new Error("CipherError");
      return readOutputString();
    },
    english_fit(text) {
      const { ptr, len } = passString(text);
      const fit = wasm.ciphers_english_fit(ptr, len);
      wasm.ciphers_free(ptr, len);
      return fit;
    },
    index_of_coincidence(text) {
      const { ptr, len } = passString(text);
      const ioc = wasm.ciphers_index_of_coincidence(ptr, len);
      wasm.ciphers_free(ptr, len);
      return ioc;
    },
    estimate_key_length(text) {
      const { ptr, len } = passString(text);
      const kl = wasm.ciphers_estimate_key_length(ptr, len);
      wasm.ciphers_free(ptr, len);
      return kl;
    },
    recover_key(text) {
      const { ptr, len } = passString(text);
      const ok = wasm.ciphers_recover_key(ptr, len);
      wasm.ciphers_free(ptr, len);
      if (ok === 0) throw new Error("CipherError");
      return readOutputString();
    },
    column_fit(text, key) {
      const t = passString(text);
      const k = passString(key);
      const fitsLen = wasm.ciphers_column_fit(t.ptr, t.len, k.ptr, k.len);
      wasm.ciphers_free(t.ptr, t.len);
      wasm.ciphers_free(k.ptr, k.len);
      if (fitsLen === 0) throw new Error("CipherError");
      const outPtr = wasm.ciphers_fits_ptr();
      const arr = new Float64Array(wasm.memory.buffer, outPtr, fitsLen);
      return Array.from(arr);
    }
  };
}
