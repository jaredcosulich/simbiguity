---
title: "Rhythms uses the signals toolkit for its spectrum"
mode: backend
createdAt: "2026-12-11T17:00:00Z"
source: manual
---

## Summary

`simbiguity-signals` was built as the one shared toolkit for sampling, filters and spectra for the brain and body engines. `simbiguity-rhythms` landed two commits later with its own FFT spectrum: `power_spectrum` and `peak_frequency_hz` in `crates/simbiguity-rhythms/src/jansen_rit.rs` (near lines 309 and 353). It doesn't depend on `simbiguity-signals`. Two spectrum implementations can drift apart and give different answers for the same trace.

## Implementation

**File**: `crates/simbiguity-rhythms/Cargo.toml`
**File**: `crates/simbiguity-rhythms/src/jansen_rit.rs`
**File**: `crates/simbiguity-rhythms-wasm/src/` (wherever it calls these)
**File**: `site/js/engines/rhythms.js` and `site/demos/rhythms/` (only if their outputs change)

1. Add `simbiguity-signals` as a dependency. It is a Layer-1 foundation crate, so this fits the layer table. If `repo-rules`' architecture check disagrees, follow it and explain.
2. Replace the rhythms spectrum code with `simbiguity_signals::welch_psd` and `peak_frequency`, or the release's names for them. Delete `power_spectrum` and `peak_frequency_hz` from rhythms, or keep them only as thin wrappers if the public API must stay. If so, list that under **Changed** in `CHANGELOG.md`.
3. If signals lacks something rhythms needs, add it to signals with its own test, not to rhythms.

## Rules

- `jansen_rit_makes_alpha` keeps its meaning, a 10 ± 2 Hz peak, and its eyes-open alpha-blocking check. The Welch estimate may move the peak slightly. Report the before and after values in the commit.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `jansen_rit_makes_alpha` | 10 Hz | ±2 Hz | required | measured through `simbiguity-signals` |
| `spectrum_code_in_rhythms` | 0 | exact | required | FFT or PSD implementations left in `simbiguity-rhythms` |
| `wasm_size_rhythms` | ≤ 79500 bytes | exact | required | `simbiguity_rhythms_wasm.wasm` ≤ 79500 B (and `.simd.wasm` ≤ 78500 B), matching `site/pkg-budget.txt` without raising it |
