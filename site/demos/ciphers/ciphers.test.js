import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { loadCiphers } from "../../js/engines/ciphers.js";
import { GITANJALI_27, PRESETS, resolveActiveText, resolvePresetText } from "./passages.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WASM_PATH = path.join(__dirname, "../../pkg/simbiguity_ciphers_wasm.wasm");
const WASM_BYTES = fs.readFileSync(WASM_PATH);

// Reference Lewand (2000) English frequencies matching crates/simbiguity-ciphers/src/frequency.rs.
const LEWAND_ENGLISH_FREQUENCIES = [
  0.08167, 0.01492, 0.02782, 0.04253, 0.12702, 0.02228, 0.02015, 0.06094,
  0.06966, 0.00153, 0.00772, 0.04025, 0.02406, 0.06749, 0.07507, 0.01929,
  0.00095, 0.05987, 0.06327, 0.09056, 0.02758, 0.00978, 0.02360, 0.00150,
  0.01974, 0.00074,
];

let cachedWasm = null;
async function getCiphers() {
  if (!cachedWasm) {
    cachedWasm = await loadCiphers(WASM_BYTES, { simd: false });
  }
  return cachedWasm;
}

describe("ciphers WASM bridge and presets", () => {
  // Verifies the English frequency table returned by the real WASM bridge equals Lewand 2000 ENGLISH_FREQUENCIES with zero max abs difference.
  it("english_table_matches_engine", async () => {
    const wasm = await getCiphers();
    const got = wasm.englishFrequencies();
    assert.equal(got.length, 26);
    const maxDiff = got.reduce(
      (acc, v, i) => Math.max(acc, Math.abs(v - LEWAND_ENGLISH_FREQUENCIES[i])),
      0,
    );
    assert.equal(maxDiff, 0);
  });

  // Verifies letterFrequencies over the real WASM bridge returns exact fractions for AAB and all zeros for empty or non-letter text.
  it("letter_frequencies_of_aab_over_wasm", async () => {
    const wasm = await getCiphers();
    const freqs = wasm.letterFrequencies("AAB");
    assert.equal(freqs.length, 26);
    assert.ok(Math.abs(freqs[0] - 2 / 3) < 1e-12);
    assert.ok(Math.abs(freqs[1] - 1 / 3) < 1e-12);
    for (let i = 2; i < 26; i++) {
      assert.equal(freqs[i], 0);
    }

    const empty = wasm.letterFrequencies("");
    assert.equal(empty.length, 26);
    assert.ok(empty.every((v) => v === 0));

    const punctuationOnly = wasm.letterFrequencies("12345 !@#");
    assert.equal(punctuationOnly.length, 26);
    assert.ok(punctuationOnly.every((v) => v === 0));
  });

  // Verifies the real WASM bridge recovers the break preset keyword FLAME with high column fits and flags a single wrong letter in FLAMB.
  it("break_preset_recovers_its_key", async () => {
    const wasm = await getCiphers();
    const ciphertext = resolvePresetText(wasm, "break");
    assert.ok(ciphertext.length > 100);
    assert.notEqual(ciphertext, GITANJALI_27);

    const recovered = wasm.recover_key(ciphertext);
    assert.equal(recovered, PRESETS.break.key);

    const goodFits = wasm.column_fit(ciphertext, recovered);
    assert.equal(goodFits.length, PRESETS.break.key.length);
    for (const fit of goodFits) {
      assert.ok(fit > 0.85, `expected high column fit, got ${fit}`);
    }

    const wrongFits = wasm.column_fit(ciphertext, "FLAMB");
    assert.equal(wrongFits.length, 5);
    for (let i = 0; i < 4; i++) {
      assert.ok(wrongFits[i] > 0.85, `column ${i} should remain high, got ${wrongFits[i]}`);
    }
    assert.ok(wrongFits[4] < 0.4, `wrong column 4 should have low fit, got ${wrongFits[4]}`);
  });

  // Verifies the caesar preset enciphers Gitanjali 27 under shift 3 so peak frequency shifts three letters from E to H.
  it("caesar_preset_shifts_frequencies", async () => {
    const wasm = await getCiphers();
    const ciphertext = resolvePresetText(wasm, "caesar");
    assert.equal(wasm.decipher_shift(ciphertext, PRESETS.caesar.shift), GITANJALI_27);

    const freqs = wasm.letterFrequencies(ciphertext);
    // Shift 3 moves E (index 4) to H (index 7).
    assert.ok(freqs[7] > freqs[4], `expected shifted peak at H (${freqs[7]}) > E (${freqs[4]})`);
  });
});

describe("resolvePresetText and resolveActiveText", () => {
  // Verifies resolvePresetText and resolveActiveText prefer custom text, resolve known presets, and return empty string for missing inputs.
  it("prefers custom text resolves known presets and handles unknown presets", async () => {
    const wasm = await getCiphers();
    assert.equal(resolvePresetText(null, "break"), "");
    assert.equal(resolvePresetText(wasm, ""), "");
    assert.equal(resolvePresetText(wasm, "unknown"), "");

    const presetText = resolvePresetText(wasm, "caesar");
    assert.equal(resolveActiveText(wasm, { text: "", preset: "caesar" }), presetText);
    assert.equal(resolveActiveText(wasm, { text: "CUSTOM", preset: "caesar" }), "CUSTOM");
    assert.equal(resolveActiveText(wasm, { text: "", preset: "" }), "");
  });
});
