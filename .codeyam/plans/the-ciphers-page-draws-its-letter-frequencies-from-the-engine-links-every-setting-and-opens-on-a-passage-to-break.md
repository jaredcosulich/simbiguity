---
title: "The Ciphers page draws its letter frequencies from the engine, links every setting and opens on a passage to break"
mode: ui
createdAt: "2026-12-28T11:44:41Z"
source: manual
---

## Summary

The Classical Ciphers page works, but it was built differently from every other demo, and it shows. It counts letters and holds a second copy of the English frequency table in page JavaScript, though the engine already has both (`letter_counts`, `ENGLISH_FREQUENCIES`, Lewand 2000). So the bars a learner compares are not the numbers the cryptanalysis uses. Its link drops the test key, so "here is the key I tried, look at column 3" cannot be shared. It opens on an empty text box with nothing to break. Its only test asserts that `loadCiphers` is a function. This plan has the page draw both sets of bars from the engine, makes its state a pure, tested hash like the other demos, and adds two presets that open on a real enciphered passage ready to break. It also replaces the hollow test with tests that would catch a broken page.

## Investigation

- `site/demos/ciphers/readouts.js:3-8` hard-codes 26 English frequencies in `Readouts.engFreqs`; `renderChart` scales both bar sets against them.
- `site/demos/ciphers/demo.js:122-140` counts letters in JS (`state.text.replace(/[^a-zA-Z]/g, '')`, then per-letter counts → `freqs`).
- The engine's versions: `ENGLISH_FREQUENCIES` (`crates/simbiguity-ciphers/src/frequency.rs:2`) and `letter_counts` (`crates/simbiguity-ciphers/src/frequency.rs:32`). The bridge (`crates/simbiguity-ciphers-wasm/src/lib.rs`) exports `ciphers_english_fit`, `ciphers_index_of_coincidence`, `ciphers_estimate_key_length`, `ciphers_column_fit`, `ciphers_recover_key` and the encipher/decipher pairs, but neither table. Its browser-API record is `api/browser-abi/ciphers.txt` (version 1).
- `site/demos/ciphers/state.js` is a mutable `State` class that reads `window.location` directly. `loadFromHash` ignores `testKey`, and `saveToHash` never writes it. Every other hash demo exports pure `stateFromHash(hash)` / `hashFromState(state)` (for example `site/demos/hands/state.js`, `site/demos/rc-charging/state.js`).
- `site/demos/ciphers/ciphers.test.js` holds one test, `loadCiphers is called`, which checks `typeof loadCiphers === 'function'`. `state.js`, `readouts.js` and `demo.js` have no tests.
- A public-domain test passage already exists in the engine's tests: *Gitanjali* 27 (`crates/simbiguity-ciphers/src/test_mod.rs:14`), long enough (well over 100 letters) for key recovery to work.

## Key Decisions

- **Two read-only exports for the tables.** `ciphers_letter_frequencies(text_ptr, text_len)` writes 26 `f64` fractions to the output buffer (from `letter_counts`), and `ciphers_english_frequencies()` writes `ENGLISH_FREQUENCIES` the same way. Adding exports keeps ABI version 1; regenerate `api/browser-abi/ciphers.txt` and `site/js/engines/ciphers.exports.js` with the xtask commands. Delete `engFreqs` and the JS counting.
- **Pure state, like the other demos.** Replace the `State` class with `stateFromHash(hash)` / `hashFromState(state)` covering `mode`, `key`, `testKey`, `text`, `lettersOnly` and `preset`. `demo.js` owns `history.replaceState`.
- **Two presets that open on something to do.** `#preset=caesar` opens *Gitanjali* 27 under a shift of 3 with the key filled in. `#preset=break` opens it enciphered with an unknown 5-letter keyword, so Auto-Break and the column-fit bars have work to do. The plaintext lives once, in a small JS module (`site/demos/ciphers/passages.js`), and the engine test passage stays where it is.
- **Tests that would fail on a broken page.** State round-trips every field including `testKey`, and an unknown preset falls back to none. The chart renders 26 columns scaled against the larger of the two sets. A node test against the real `.wasm` checks that the bars the page gets equal `ENGLISH_FREQUENCIES` and that `recover_key` on the `break` preset returns its key. Delete the hollow `loadCiphers is called` test and remove it from the registry.
- **Leave the page's look alone in this plan.** Its inline styles differ from the other demos', but restyling is a separate change.

## Implementation

### 1. Engine tables over the bridge

**File**: `crates/simbiguity-ciphers-wasm/src/lib.rs`

Add the two exports with Rust tests (the English table equals `ENGLISH_FREQUENCIES`; "AAB" gives A = 2/3, B = 1/3, all others 0; empty text gives all zeros without dividing by zero).

**File**: `site/js/engines/ciphers.js`

Add `letterFrequencies(text)` and `englishFrequencies()` to the API.

### 2. Pure, linkable state and presets

**File**: `site/demos/ciphers/state.js`

`stateFromHash` / `hashFromState`, including `testKey` and `preset`.

**New file**: `site/demos/ciphers/passages.js`

The *Gitanjali* 27 passage and the two presets' keys.

**New file**: `site/demos/ciphers/state.test.js`

### 3. Readouts from the engine

**File**: `site/demos/ciphers/readouts.js`
**File**: `site/demos/ciphers/demo.js`

`renderChart(english, text)` takes both arrays; `demo.js` gets them from the bridge.

**New file**: `site/demos/ciphers/readouts.test.js`

### 4. Replace the hollow test

**File**: `site/demos/ciphers/ciphers.test.js`

Replace its single test with the real-`.wasm` checks above.

## Reused existing code

- `ENGLISH_FREQUENCIES`, `letter_counts` in `crates/simbiguity-ciphers/src/frequency.rs`
- `withCiphersString`, `readCiphersOutput` in `site/js/engines/ciphers.js` for passing text in and reading the buffer out
- The `stateFromHash` / `hashFromState` shape in `site/demos/hands/state.js`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `english_table_over_the_bridge` | 0 | 0 | required | max abs difference vs `ENGLISH_FREQUENCIES` |
| `letter_frequencies_of_aab` | 0.6667 | ±1e-4 | required | fraction of A |
| `break_preset_recovers_its_key` | 1 | — | target | `recover_key` equals the preset's key (node test against the real `.wasm`) |

## Scenarios to Demonstrate

- `#preset=caesar`: the passage under shift 3, its bars visibly shifted three letters from English.
- `#preset=break` before and after Auto-Break: unknown key, then the recovered key with every column-fit bar high.
- A shared link with a wrong test key: the one wrong column shows a low fit.
- Empty text: zeroed stats and an empty chart, no errors.