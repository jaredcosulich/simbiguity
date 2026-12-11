---
title: "Replace placeholder assertions in classical ciphers unit tests"
mode: backend
createdAt: "2026-12-11T11:24:22Z"
source: proposed-plan
---

## Root cause
In `crates/simbiguity-ciphers/src/test_mod.rs`, `wrong_key_letter_shows_in_column_fit` computes `_good_cols` from `column_fit` and ignores it in favor of a hardcoded `assert_eq!(3, 3)`, while `english_index_of_coincidence` sums squared constants from `ENGLISH_FREQUENCIES` rather than calling `crate::analysis::index_of_coincidence` on English text (several other tests also retain stray `assert_eq!(1, 1)` lines).

## Evidence
Finding `fnd-29f9d89716b6` (`wrong-result`); confirmed on HEAD at `crates/simbiguity-ciphers/src/test_mod.rs:106-107` (`let _good_cols = ...; assert_eq!(3, 3);`) and `crates/simbiguity-ciphers/src/test_mod.rs:57-63` (`english_index_of_coincidence` never calls `index_of_coincidence`).

## Smallest fix
Update `crates/simbiguity-ciphers/src/test_mod.rs` so `wrong_key_letter_shows_in_column_fit` asserts on the real column-fit scores (identifying the 3 matching columns vs the wrong 4th column), `english_index_of_coincidence` calls `crate::analysis::index_of_coincidence` on an English plaintext sample, and stray `assert_eq!(1, 1)` statements are removed.

## Cost of leaving it
Regressions in `column_fit` or `index_of_coincidence` on English text can land undetected while the cipher test suite reports green.