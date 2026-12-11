---
title: "Classical ciphers as an engine: shift and keyword ciphers, letter frequencies, and the tools that break them"
mode: ui
createdAt: "2026-12-10T12:51:13Z"
source: manual
---

## Summary

Classical ciphers become a simbiguity engine, so a cipher puzzle's answer comes from the simulation, never a stored string. The engine covers the shift (Caesar) cipher, the keyword (Vigenère) cipher, and the tools that break them: letter counts against English letter frequencies, a fit score for how English a text reads, the index of coincidence, and an estimate of a keyword's length. The first consumer is the House of Ambiguity's Library. Its lettered shelf is enciphered with the keyword LAMP, taken from the *Gitanjali* line Mira underlined. The house has the clue cards and discoveries in place, and its build recorded that the shelf itself waits on "a simbiguity cipher engine". The engine also gives the house's feedback system what it needs for an iterative cipher puzzle. For a guessed key, it says how English-like the text under each letter of that key reads, so a player who tries LAMB sees three letters fit and one doesn't, without the engine ever knowing the answer. Anne Lister's coded diary and the sigils sentence in the brainstorm can build on it later.

## Key Decisions

- **A new engine crate, `simbiguity-ciphers`.**
  - It is `#![no_std]` with `alloc` and depends only on `simbiguity-core` and `simbiguity-math`.
  - It is registered as an Engine-layer crate and exposed through the facade under a `ciphers` feature.
  - Text is handled as the 26 Latin letters. Case is folded, and everything else (spaces, punctuation) passes through untouched by default. A `letters_only` option strips it, as period cipher practice did.
- **English letter frequencies are cited data.** A table of the 26 relative frequencies (from Wikipedia's "Letter frequency", which reproduces Lewand, *Cryptological Mathematics*, 2000) is stored with its source. The plan's numbers come from that table: E 12.7 %, T 9.1 %, A 8.2 %, and their sum of squares is 0.0655.
- **No answer key inside the engine.** Every scoring function measures a text against English statistics:
  - chi-squared against the frequency table, and a 0–1 fit score from it
  - index of coincidence
  - per-key-letter column fit

  None of them takes the plaintext. The puzzle decides what counts as solved, for example a fit above a threshold or a readable word list the house supplies.
- **Breaking is deterministic, with no search "until close".**
  - The keyword length is estimated by Friedman's index-of-coincidence method, with the Kasiski repeat distances as a cross-check.
  - Each key letter is recovered by testing all 26 shifts of its column and keeping the best chi-squared, with ties broken by alphabet order.
  - The work is bounded: key lengths up to 20.
- **Errors, not panics.** An empty key, a key with no letters, or a key length of 0 or over 20 returns `CipherError`.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-ciphers/src/lib.rs`
**New file**: `crates/simbiguity-ciphers/src/shift.rs`
**New file**: `crates/simbiguity-ciphers/src/keyword.rs`
**New file**: `crates/simbiguity-ciphers/src/frequency.rs`
**New file**: `crates/simbiguity-ciphers/src/analysis.rs`
**New file**: `crates/simbiguity-ciphers/src/error.rs`

- `shift::encipher/decipher(text, shift)` and `keyword::encipher/decipher(text, key)`.
- `frequency`: the cited English table, `letter_counts`, `chi_squared` and `english_fit`.
- `analysis`: `index_of_coincidence`, `estimate_key_length`, `recover_key`, and `column_fit(ciphertext, key) -> Vec<f64>` (one fit per key letter, for iterative feedback).

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `.codeyam/editor.json`

- Add the workspace member.
- Add the facade's `ciphers` feature and dependency.
- Register the crate as `Layer::Engine` in the architecture test.
- Add a `testPartitions` entry for the crate. The last new crate (terrain) was blocked at push without one.

### 3. Bridge and demo

**New file**: `crates/simbiguity-ciphers-wasm/src/lib.rs`
**New file**: `site/demos/ciphers/index.html` (with `demo.js`, `state.js`, `readouts.js` and their tests, following `site/demos/flocks/`)
**File**: `site/docs/browser-api.md`

The demo page lets a visitor:

- type or paste a message and encipher it with a keyword
- see the ciphertext's letter chart against English and its index of coincidence
- try a key and watch each key letter's column fit
- press "Break it" to watch the length estimate and the recovered key

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

An Unreleased **Added** entry, and a model card. The card states that the frequencies are for modern English prose, so short texts (under about 100 letters) break unreliably, and that the engine handles only the Latin alphabet. It cites the Wikipedia pages for letter frequency, the Vigenère cipher and the index of coincidence.

## Reused existing code

- The engine crate layout, wasm bridge and demo structure of `crates/simbiguity-flocks/src/lib.rs`, `crates/simbiguity-flocks-wasm/src/lib.rs` and `site/demos/flocks/demo.js`
- Layer registration in `xtask/src/architecture_tests.rs` and facade features in `crates/simbiguity/Cargo.toml`
- Nothing equivalent exists: no cipher, letter-frequency or index-of-coincidence code anywhere in `crates/` (searched for cipher, vigen and frequency analysis).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `keyword_cipher_matches_the_textbook_example` | 1 | exact | required | ATTACKATDAWN with key LEMON gives LXFOPVEFRNHR |
| `shift_of_three_is_caesar` | 1 | exact | required | HELLO gives KHOOR |
| `decipher_undoes_encipher` | 1 | exact | required | round trip for every key length 1–20 on a fixed text |
| `frequency_table_sums_to_one` | 1.0 | ±0.001 | required | cited English table |
| `english_index_of_coincidence` | 0.0655 | ±0.0005 | required | sum of squared table frequencies |
| `random_letters_index_of_coincidence` | 0.0385 | ±0.003 | required | 1/26, uniform seeded text of 20 000 letters |
| `lamp_key_length_is_found` | 4 | exact | required | Gitanjali 27 (Project Gutenberg), at least 300 letters, enciphered with LAMP |
| `lamp_key_is_recovered` | 1 | exact | target | `recover_key` returns LAMP for that text |
| `wrong_key_letter_shows_in_column_fit` | 3 | exact | required | trying LAMB on that text: three columns fit English, the B column doesn't |
| `punctuation_passes_through` | 1 | exact | required | spaces and punctuation unchanged unless letters_only |

## Scenarios to Demonstrate

- A Gitanjali passage enciphered with LAMP: its flat letter chart beside English's
- Trying FLAME, then LAMB, then LAMP: the column fits rise to all four
- "Break it": the key length found as 4 and the key recovered
- A short message of 40 letters, where breaking honestly fails and the page says why