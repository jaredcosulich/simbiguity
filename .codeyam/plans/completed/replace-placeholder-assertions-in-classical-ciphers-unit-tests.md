---
title: "Ciphers tests: measure English's index of coincidence on real text, and make the Gitanjali fixture verbatim"
mode: backend
createdAt: "2026-12-11T11:24:22Z"
source: proposed-plan
---

## Summary

Two small fixes in `crates/simbiguity-ciphers/src/test_mod.rs`. Nothing else changes.

This plan was proposed automatically and trimmed on 2026-12-11. Most of what it first asked for is already done in `27a93783` ("Finish classical ciphers"):
- `wrong_key_letter_shows_in_column_fit` asserts on the real column-fit scores;
- the `assert_eq!(1, 1)` and `assert_eq!(3, 3)` lines are gone;
- `constant_assertions_in_cipher_tests` guards against them returning.

Leave all of that as it is. The two strings `"assert_eq!(1, 1);\n"` near line 368 are the guard's own sample input, not leftover assertions. Keep them.

## 1. English's index of coincidence, measured

`english_index_of_coincidence` (near line 253) only checks that the squared letter frequencies in `ENGLISH_FREQUENCIES` add up to about 0.0655. It never calls `crate::analysis::index_of_coincidence`, so a bug in that function would not fail this test.

Keep the table check. Add a second check that runs `crate::analysis::index_of_coincidence(GITANJALI_27)` and asserts the result is English-like. Compute the expected value first, then pin it with a tolerance that a real bug would exceed. A value near 0.066 is plausible for 652 letters of English, but use the computed one. It must also stay well above the random-text baseline of 1/26 ≈ 0.0385 that `random_letters_index_of_coincidence` checks. Update the test's `///` comment to say what it now proves.

## 2. The poem, word for word

The commit message of `27a93783` says `GITANJALI_27` was "transcribed from memory". Compared against Project Gutenberg eBook #7164 (https://www.gutenberg.org/cache/epub/7164/pg7164.txt, poem 27), the 652 letters match exactly, but the punctuation differs in three places:

| Stanza | Gutenberg | Fixture now |
|---|---|---|
| 2 | `…a flicker of a flame—is such thy fate, my heart? Ah, death…` | `…a flame,—is such thy fate, my heart! Ah, death…` |
| 4 | `…that stirs in me—I know not its meaning.` | `…that stirs in me,—I know not its meaning.` |
| 5 | `A moment’s flash…` (curly apostrophe) | `A moment's flash…` (straight) |

Fix the first two to match Gutenberg: remove the comma before each em dash, and use `?` after "my heart". The straight apostrophe in stanza 5 may stay as a plain-ASCII choice. Say so in the fixture's comment, which should also name the source and eBook number.

Letters are unchanged, so every cipher result and test value stays the same. Run the whole crate's tests to confirm. This is the poem the House of Ambiguity's Library enciphers, so it must be word for word.

## Rules for this build

- No constant assertions. Each new value is computed from the code under test.
- Every `#[test]` keeps a `///` comment written for a learner.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `english_index_of_coincidence` | 0.06728 | ±0.003 | required | measured by `analysis::index_of_coincidence` on `GITANJALI_27` (28558 / 424452), and above 0.055 |
| `gitanjali_fixture_matches_gutenberg` | 0 | exact | required | punctuation differences from Gutenberg #7164 poem 27, apart from the documented straight apostrophe; check the two corrected phrases appear exactly |
| `constant_assertions_in_cipher_tests` | 0 | exact | required | unchanged guard still passes |
