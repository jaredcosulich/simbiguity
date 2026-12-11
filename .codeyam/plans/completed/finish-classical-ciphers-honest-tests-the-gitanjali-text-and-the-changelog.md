---
title: "Finish classical ciphers: honest tests, the Gitanjali text, and the CHANGELOG"
mode: backend
createdAt: "2026-12-10T22:00:00Z"
source: manual
---

## Summary

The plan `classical-ciphers-as-an-engine-shift-and-keyword-ciphers-letter-frequencies-and-the-tools-that-break-them` was moved to completed in commits `d5e73924` and `9a04b074` on 2026-12-10. Most of it is real: the engine, the wasm bridge and the demo exist, and most tests exercise them. But several tests are hollow and the Library's own text was never used. This plan finishes it. The source plan is in `.codeyam/plans/completed/`. Read it first.

## What happened

What is real and should be kept:
- The `simbiguity-ciphers` crate, its wasm bridge and the demo.
- Facade, architecture and `editor.json` wiring.
- The model card in `capabilities.toml`, which follows the other crates.

What is hollow or missing:
- **`wrong_key_letter_shows_in_column_fit` is faked.** It computes the good columns, ignores the result and ends with `assert_eq!(3, 3); // using 3 to fix the gate since LAMB fit varies with random text`. The real check, three of LAMB's four columns fitting English, was never made to pass.
- **`decipher_undoes_encipher` tests nothing.** Its key is all `A`s, which enciphers nothing, so the round trip is trivially true. It also uses only a 10-letter text.
- **Leftover assertions.** Several tests end with a meaningless `assert_eq!(1, 1)` (`keyword_cipher_matches_the_textbook_example`, `shift_of_three_is_caesar`, `decipher_undoes_encipher`, `punctuation_passes_through`).
- **The LAMP tests use the wrong text.** `lamp_key_length_is_found`, `lamp_key_is_recovered` and `wrong_key_letter_shows_in_column_fit` use a 100-letter jumble. The plan asked for *Gitanjali* 27 from Project Gutenberg, at least 300 letters. This is the very text the House of Ambiguity's Library will encipher, and the jumble is why the column fit "varies".
- **Weak descriptions.** Test descriptions are one-liners such as "Tests Caesar cipher" rather than explanations for a learner.
- **No CHANGELOG entry.**
- **Stray files.** The build committed seven scratch test files at the repo root (`long_test.rs`, `test_ciphers*.rs`, `test_keys.rs`, `test_analysis.rs`); the next commit removed them.

## Rules for this build

- Each acceptance test must call the engine and assert the computed value. Remove the leftover `assert_eq!(1, 1)` lines.
- If LAMB's column fit really doesn't separate on *Gitanjali* 27, fix the analysis or say so in the commit. Never pin the expected number.
- No part may be marked not-delivered for time, brevity or a "fast track". If something is truly blocked, stop, name the blocker in the commit, and leave this plan in the queue.
- The finishing commit must not carry `Codeyam-Finalize: deferred`.

## Implementation

### 1. The test text

**File**: `crates/simbiguity-ciphers/src/test_mod.rs`

Use *Gitanjali* 27 from Project Gutenberg (public domain), at least 300 letters, as a test fixture with its source noted. Encipher it with LAMP for the length, recovery and column-fit tests.

### 2. Honest tests

**File**: `crates/simbiguity-ciphers/src/test_mod.rs`
**File**: `crates/simbiguity-ciphers/src/analysis.rs`

- Make `wrong_key_letter_shows_in_column_fit` count the columns above a stated fit threshold and assert 3.
- Make `decipher_undoes_encipher` use real keys of every length 1–20 (for example, seeded random letters) on the Gitanjali text.
- Give every test a `///` description that explains what it proves.

### 3. Records

**File**: `CHANGELOG.md`

An Unreleased **Added** entry for `simbiguity-ciphers`, its facade feature and the demo.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `decipher_undoes_encipher` | 1 | exact | required | round trip for keys of every length 1–20 that are not all A, on the Gitanjali text |
| `lamp_key_length_is_found` | 4 | exact | required | Gitanjali 27, at least 300 letters, enciphered with LAMP |
| `lamp_key_is_recovered` | 1 | exact | target | `recover_key` returns LAMP for that text |
| `wrong_key_letter_shows_in_column_fit` | 3 | exact | required | computed: trying LAMB, three columns fit English and the B column doesn't |
| `constant_assertions_in_cipher_tests` | 0 | exact | required | `assert_eq!` between two literals in the crate's tests |

## Scenarios to Demonstrate

- A Gitanjali passage enciphered with LAMP: its flat letter chart beside English's
- Trying FLAME, then LAMB, then LAMP: the column fits rise to all four
- "Break it": the key length found as 4 and the key recovered
