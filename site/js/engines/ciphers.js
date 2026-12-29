import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./ciphers.exports.js";

export { EXPORTS };

export const ENGINE = "ciphers";
export const EXPORT_PREFIX = "ciphers_";
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

const theEncoder = new TextEncoder();
const theDecoder = new TextDecoder();

/**
 * Fetches, instantiates and checks the ciphers bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [url]
 * @param {{ simd?: boolean }} [options]
 */
export async function loadCiphers(
  url = new URL("../../pkg/simbiguity_ciphers_wasm.wasm", import.meta.url),
  options,
) {
  return ciphersApi(await loadBridge(url, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function ciphersFromExports(exports) {
  return ciphersApi(bridgeFromExports(exports, SPEC));
}

/** Allocates a UTF-8 string in WASM memory, runs `fn(ptr, len)`, and frees it. */
export function withCiphersString(wasm, text, fn) {
  const bytes = theEncoder.encode(text);
  const ptr = wasm.ciphers_alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  try {
    return fn(ptr, bytes.length);
  } finally {
    wasm.ciphers_free(ptr, bytes.length);
  }
}

/** Decodes the UTF-8 string currently stored in the ciphers output buffer. */
export function readCiphersOutput(wasm) {
  const ptr = wasm.ciphers_out_ptr();
  const len = wasm.ciphers_out_len();
  if (len === 0) return "";
  return theDecoder.decode(new Uint8Array(wasm.memory.buffer, ptr, len));
}

/** Decodes little-endian IEEE 754 `f64` values from the ciphers output buffer. */
export function readCiphersF64Output(wasm) {
  const ptr = wasm.ciphers_out_ptr();
  const len = wasm.ciphers_out_len();
  if (len === 0) return [];
  const count = Math.floor(len / 8);
  const view = new DataView(wasm.memory.buffer, ptr, count * 8);
  const out = new Array(count);
  for (let i = 0; i < count; i++) {
    out[i] = view.getFloat64(i * 8, true);
  }
  return out;
}

function ciphersApi(bridge) {
  const wasm = bridge.exports;

  return {
    bridge,
    encipher_shift(text, shift) {
      return withCiphersString(wasm, text, (ptr, len) => {
        wasm.ciphers_encipher_shift(ptr, len, shift);
        return readCiphersOutput(wasm);
      });
    },
    decipher_shift(text, shift) {
      return withCiphersString(wasm, text, (ptr, len) => {
        wasm.ciphers_decipher_shift(ptr, len, shift);
        return readCiphersOutput(wasm);
      });
    },
    encipher_keyword(text, key) {
      return withCiphersString(wasm, text, (tPtr, tLen) =>
        withCiphersString(wasm, key, (kPtr, kLen) => {
          const ok = wasm.ciphers_encipher_keyword(tPtr, tLen, kPtr, kLen);
          if (ok === 0) throw new Error("CipherError");
          return readCiphersOutput(wasm);
        }),
      );
    },
    decipher_keyword(text, key) {
      return withCiphersString(wasm, text, (tPtr, tLen) =>
        withCiphersString(wasm, key, (kPtr, kLen) => {
          const ok = wasm.ciphers_decipher_keyword(tPtr, tLen, kPtr, kLen);
          if (ok === 0) throw new Error("CipherError");
          return readCiphersOutput(wasm);
        }),
      );
    },
    english_fit(text) {
      return withCiphersString(wasm, text, (ptr, len) => wasm.ciphers_english_fit(ptr, len));
    },
    letterFrequencies(text) {
      return withCiphersString(wasm, text, (ptr, len) => {
        wasm.ciphers_letter_frequencies(ptr, len);
        return readCiphersF64Output(wasm);
      });
    },
    englishFrequencies() {
      wasm.ciphers_english_frequencies();
      return readCiphersF64Output(wasm);
    },
    index_of_coincidence(text) {
      return withCiphersString(wasm, text, (ptr, len) => wasm.ciphers_index_of_coincidence(ptr, len));
    },
    estimate_key_length(text) {
      return withCiphersString(wasm, text, (ptr, len) => wasm.ciphers_estimate_key_length(ptr, len));
    },
    recover_key(text) {
      return withCiphersString(wasm, text, (ptr, len) => {
        const ok = wasm.ciphers_recover_key(ptr, len);
        if (ok === 0) throw new Error("CipherError");
        return readCiphersOutput(wasm);
      });
    },
    column_fit(text, key) {
      return withCiphersString(wasm, text, (tPtr, tLen) =>
        withCiphersString(wasm, key, (kPtr, kLen) => {
          const fitsLen = wasm.ciphers_column_fit(tPtr, tLen, kPtr, kLen);
          if (fitsLen === 0) throw new Error("CipherError");
          const outPtr = wasm.ciphers_fits_ptr();
          return Array.from(new Float64Array(wasm.memory.buffer, outPtr, fitsLen));
        }),
      );
    },
  };
}
