---
title: "One deterministic pow10 and log10 in simbiguity-math instead of seven private copies"
mode: backend
createdAt: "2026-12-28T11:44:26Z"
source: manual
---

## Summary

Seven private copies of `10^x` and `log10(x)` are scattered across five crates, each written as `exp(x · ln 10)` or `ln(x) / ln 10` over `simbiguity_math::float`. The follow-up from the night-sky plan named two of them; there are seven. Each copy is a chance for one crate to drift (switch to `powf`, lose determinism on one platform) while the others don't. This plan adds `pow10` and `log10` to `simbiguity_math::float` once, with tests, and replaces every copy with a call to it. Results stay bit-identical because the formula is the same.

## Investigation

- `pow10` copies:
  - `crates/simbiguity-groundwater/src/carbonate.rs:240` — `float::exp(x * LN_10)`
  - `crates/simbiguity-quakes/src/magnitude.rs:81` — `pub(crate)`, same formula, doc says "computed deterministically via `simbiguity_math::float::exp`"
  - `crates/simbiguity-sky/src/night.rs:60` — `exp(x * core::f64::consts::LN_10)`, with its own test `pow10_is_ten_to_the_power` at line 263
  - `crates/simbiguity-render/src/vision.rs:351` — `pub(crate)`, same formula
- `log10` copies:
  - `crates/simbiguity-quakes/src/magnitude.rs:75`
  - `crates/simbiguity-render/src/vision.rs:346`, tested with `pow10` by `log10_and_pow10_are_inverses` (line 695)
  - `crates/simbiguity-materials/src/derived.rs:268`, tested by `log10_matches_std` (line 382)
- Inline `exp(… * LN_10)` uses that are really `pow10` of an expression: `crates/simbiguity-lava/src/rheology.rs:74`, `crates/simbiguity-sky/src/atmosphere.rs:157`, `crates/simbiguity-render/src/photometry_lm63.rs:189`.
- `crates/simbiguity-math/src/float.rs` (845 lines) already provides `exp`, `ln`, `powf`, `sqrt` and the trig functions every crate above depends on. Every crate above already depends on `simbiguity-math`.

## Key Decisions

- **Put them in `simbiguity_math::float`, next to `exp` and `ln`.** That is where every caller already gets `exp` from, and the math crate is the foundation layer every engine may use.
- **Keep the exact formula `exp(x · LN_10)` and `ln(x) / LN_10`.** Swapping to a different algorithm would change last-bit results and break determinism fingerprints for no gain. Bit-identical output is the acceptance bar.
- **Move the tests, don't duplicate them.** The three existing tests (`pow10_is_ten_to_the_power`, `log10_and_pow10_are_inverses`, `log10_matches_std`) move to `float.rs` as the definition's tests; the per-crate copies and their tests go.
- **Replace the three inline `exp(… * LN_10)` sites too** where they read as "ten to the power". Leave `photometry_lm63.rs:187` (`floor(ln(v)/LN_10)`) as `floor(log10(v))`.
- **`float.rs` is 845 lines.** It is past the 500-line budget already; adding two short functions is acceptable here, but if the size gate refuses, put them in a new `crates/simbiguity-math/src/float/decimal.rs` re-exported from `float`.

## Implementation

### 1. Add the shared functions

**File**: `crates/simbiguity-math/src/float.rs`

Add `pub fn pow10(x: f64) -> f64` and `pub fn log10(x: f64) -> f64` with doc comments, beside `exp` and `ln`. Move the three tests listed above here.

### 2. Replace the copies

**File**: `crates/simbiguity-groundwater/src/carbonate.rs`
**File**: `crates/simbiguity-quakes/src/magnitude.rs`
**File**: `crates/simbiguity-sky/src/night.rs`
**File**: `crates/simbiguity-render/src/vision.rs`
**File**: `crates/simbiguity-materials/src/derived.rs`

Delete each private `pow10` / `log10` and import `simbiguity_math::float::{pow10, log10}`.

### 3. Inline sites

**File**: `crates/simbiguity-lava/src/rheology.rs`
**File**: `crates/simbiguity-sky/src/atmosphere.rs`
**File**: `crates/simbiguity-render/src/photometry_lm63.rs`

Use the shared functions.

### 4. Glossary

Remove the per-crate `pow10` glossary entries (there are three today) and add one for `simbiguity_math::float::pow10` and `log10`.

## Reused existing code

- `exp` and `ln` in `crates/simbiguity-math/src/float.rs`
- Glossary entry `pow10` (three entries today, one per copy)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `pow10_is_ten_to_the_power` | 0 | 1e-12 | required | relative error of pow10(3) vs 1000 |
| `log10_and_pow10_are_inverses` | 0 | 1e-12 | required | |
| `private_pow10_copies` | 0 | — | target | `git grep -n "fn pow10\|fn log10" crates` outside simbiguity-math |

## Scenarios to Demonstrate

- No visual change: night-sky, earthquakes and night-vision demos render and read out the same numbers (their determinism fingerprints are unchanged).