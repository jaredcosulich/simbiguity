---
title: "Remove core::fmt and dynamic f64::clamp float formatting from WASM release paths"
mode: backend
createdAt: "2026-12-11T17:30:00Z"
source: investigation
---

## Summary

From `docs/wasm-size-report.md` (commit `8e8cb475`, `rustc 1.99.0`), 25 of 27 scalar WASM bridges ship 22–33 KB of `core::fmt`, `core::num::imp::flt2dec` (Dragon + Grisu float formatting), and panic formatting machinery — up to 38.3% of small 2D bridges like `simbiguity_hemodynamics_wasm.wasm` (26,519 B / 69,284 B).

Investigation revealed the key root cause: Rust's `f64::clamp(lo, hi)` panics with `"min > max, or either was NaN. min = {min:?}, max = {max:?}"`. Whenever `lo` or `hi` is not a compile-time constant, LLVM retains the panic branch and links `<f64 as Debug>::fmt` -> `flt2dec` (~19 KB). Removing `std::format!` in `house.rs` alone saved 0 B (`+1,001 B`) until dynamic `.clamp()` calls in `simbiguity-render` and `simbiguity-props` were also replaced with `.max(lo).min(hi)`.

Measured savings when replacing dynamic `f64::clamp` + release `format!` calls:
- `simbiguity_circuits_view_wasm.wasm`: `465,188 B` -> `438,825 B` (**-26,363 B**, -5.7%)
- `simbiguity_house_wasm.wasm`: `402,366 B` -> `377,200 B` (**-25,166 B**, -6.3%)
- `simbiguity_thermal_wasm.wasm` / `simbiguity_circuits_wasm.wasm`: **-1,416 B** from `simbiguity-plot/src/line.rs:77` alone (plus ~20–25 KB per 2D plot bridge once `simbiguity-plot/src/ticks.rs` stops calling `format!("{:.N}", tick)`).

## What to do

- Add a non-panicking `clamp_f64` / `clamp_f32` helper in `simbiguity-math` (`x.max(lo).min(hi)`) and replace dynamic-bound `.clamp(lo, hi)` calls in `simbiguity-render`, `simbiguity-props`, `simbiguity-plot`, `simbiguity-physics`, and `simbiguity-fluids`.
- Replace `format!` error strings in WASM bridges (`house`, `circuits-view`, `fluids`, etc.) with fixed strings and replace `format!("{:.N}", tick)` in `simbiguity-plot/src/ticks.rs` with a small fixed-point decimal writer.
- Measure the resulting byte drops across all 54 budgeted files and tighten `site/pkg-budget.txt` downward.

## Reproduction Test

Not a functional bug fix — this is a release WASM binary-size optimization verified by building release WASM targets and checking measured byte drops against `site/pkg-budget.txt` (with unit tests pinning the non-panicking float clamp helpers and fixed-point tick formatting).

## Acceptance Values

| Test | Expected | Tolerance | Level |
|---|---|---|---|
| `house_wasm_size_reduced` | <= -24000 | — | required |
| `circuits_view_wasm_size_reduced` | <= -25000 | — | required |
