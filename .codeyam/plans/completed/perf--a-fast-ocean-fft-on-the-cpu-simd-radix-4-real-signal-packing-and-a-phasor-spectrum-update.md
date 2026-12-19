---
title: "perf -- A fast ocean FFT on the CPU: SIMD radix-4, real-signal packing and a phasor spectrum update"
mode: backend
createdAt: "2026-12-17T14:08:25Z"
prefix: "perf"
source: manual
dependsOn: ["perf--measure-every-demo-s-speed-in-the-browser-per-demo-step-encode-and-frame-time-gated-by-ratio-budgets"]
---

## Summary

Make the ocean step fast on the CPU. `ocean_256_step_cost` (`crates/simbiguity-waves/src/cascades.rs`) measures about 24.5 ms per step against a 2.0 ms target, 12× over, as `CLAUDE.md` records. The FFT in `crates/simbiguity-math/src/fft.rs` is a plain radix-2 transform over f64 complex numbers stored as pairs, with no SIMD and no real-to-complex packing, and the spectrum update in `crates/simbiguity-waves/src/ocean.rs` calls software `sin_cos` for every bin every frame. This plan rewrites the hot path so the CPU ocean fits a frame and can afford the larger cascades the realistic sea needs.

## Key Decisions

- FFT: split real and imaginary arrays (structure of arrays), radix-4 butterflies, SIMD through the existing `F64x2`/`F32x4` layer, and real-signal packing so the six inverse transforms cost about three.
- Spectrum: advance each bin's phase with a complex rotation per step (a phasor recurrence, renormalised periodically) instead of calling `sin_cos`, keeping results deterministic.
- Offer an f32 path for display cascades, keeping f64 for the reference and tests.
- Results stay bit-identical between SIMD and scalar builds, as the SIMD layer already guarantees.

## Implementation

### 1. FFT rewrite

**File**: `crates/simbiguity-math/src/fft.rs`

SoA storage, radix-4, SIMD butterflies, real-to-complex packing; keep plan reuse.

### 2. Spectrum update

**File**: `crates/simbiguity-waves/src/ocean.rs`

Phasor recurrence instead of per-bin trigonometry.

### 3. Cascades

**File**: `crates/simbiguity-waves/src/cascades.rs`

Batch the cascade transforms; tighten the ratio budget of `ocean_256_step_cost`.

## Reused existing code

- `crates/simbiguity-math/src/simd.rs` (`F64x2`, `F32x4`, bit-identical reductions)
- `crates/simbiguity-math/src/fft.rs` (plan, twiddles, blocked transpose)
- `crates/simbiguity-core/src/timing.rs` (ratio budgets)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fft_matches_reference_dft` | 0 | 1e-12 | required | max error vs direct DFT, f64 path |
| `ocean_256_step_cost` | ≤ 6 ms | — | target | reference machine; ratio budget tightened to match |
| `ocean_256_step_cost_target` | ≤ 2 ms | — | advisory | the original target; may need the GPU path |

## Scenarios to Demonstrate

- Sea demo before/after on the browser bench
- SIMD and scalar builds producing identical waves