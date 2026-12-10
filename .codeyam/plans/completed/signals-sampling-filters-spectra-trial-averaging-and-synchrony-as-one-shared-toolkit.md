---
title: "Signals: sampling, filters, spectra, trial averaging and synchrony, as one shared toolkit"
mode: ui
createdAt: "2026-12-10T13:23:37Z"
source: manual
---

## Summary

A new foundation crate, `simbiguity-signals`, gives every engine and demo one tested way to treat a recorded quantity as a signal: sample it, filter it, find its spectrum, average repeated trials, and measure how two signals move together. Today the only signal tool is the FFT in `simbiguity-math`. The audio crate keeps its own small filters, and every new demo that plots a trace would otherwise grow its own. The first consumers are the brain and heart puzzles in the House of Ambiguity ("The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`). "A letter from Jena" needs a notch filter for mains hum and a spectrum that shows a 10 Hz rhythm. "The reading machine" needs trial averaging. It follows the preprocessing of Meta FAIR's Universal Brain Model (band-pass, 50/60 Hz notch, resampling, robust scaling clipped at ±20), so a learner can reproduce a real pipeline step by step. Useful well beyond the brain: the oscilloscope letter, organ tuning, seismographs, any noisy measurement.

## Key Decisions

- **Foundation layer, not an engine.** Filters and spectra are shared math, like the FFT. Putting them in layer 1 (depending only on `simbiguity-math`) lets every engine use them without breaking the "engines never depend on each other" rule. It has nothing to step, so it does not implement `Simulation`.
- **Plain `&[f64]` in, `Vec<f64>` out**, with the sampling rate passed explicitly in hertz. A small `Signal { rate_hz, samples }` struct is offered for convenience, not required.
- **Filters are biquads from the RBJ Audio EQ Cookbook** (low-pass, high-pass, band-pass, notch), cascaded for higher orders, with a zero-phase forward-backward option. Coefficients come from `simbiguity-math::float`, so results are bit-identical across native and WASM.
- **Spectra by Welch's method** with a Hann window and 50% overlap, normalised so the integrated power equals the signal's mean square (Parseval).
- **Synchrony measures:** cross-correlation, magnitude-squared coherence, and the phase-locking value via the FFT-based analytic signal (Hilbert transform).
- **Epochs and averaging:** cut a signal around event times, baseline-correct, average. The test of averaging is the √N law, the reason evoked responses are visible at all.
- **Robust scaling:** median and interquartile range, then clipping, exactly the Universal Brain Model's per-channel step.
- **Errors, not panics:** a rate ≤ 0, a cutoff at or above Nyquist, or an empty signal returns `SignalError`.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-signals/src/lib.rs`
**New file**: `crates/simbiguity-signals/src/sampling.rs` — resampling (polyphase or windowed-sinc), `alias_frequency(f, rate)`, Nyquist
**New file**: `crates/simbiguity-signals/src/filter.rs` — `Biquad`, `Cascade`, `filtfilt`, frequency response
**New file**: `crates/simbiguity-signals/src/spectrum.rs` — windows, `welch_psd`, `band_power`, peak frequency
**New file**: `crates/simbiguity-signals/src/epochs.rs` — epoching, baseline correction, averaging
**New file**: `crates/simbiguity-signals/src/sync.rs` — cross-correlation, coherence, analytic signal, phase-locking value
**New file**: `crates/simbiguity-signals/src/scaling.rs` — robust scaling and clipping
**New file**: `crates/simbiguity-signals/src/error.rs`
**New file**: `crates/simbiguity-signals/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

Add the workspace member; a `signals` feature on the umbrella; `Layer::Foundation` in `LAYER_TABLE` and the layer table in `ARCHITECTURE.md`; a `testPartitions` entry.

### 3. Bridge and demo

**New file**: `crates/simbiguity-signals-wasm/src/lib.rs`
**New file**: `site/demos/signals/index.html` (with `demo.js`, `state.js` and tests, following `site/demos/flocks/`)

The page shows a synthetic "recording": a 10 Hz rhythm buried in 50 Hz hum and white noise. A visitor changes the sampling rate and watches a 130 Hz tone alias to 70 Hz, adds a notch, sweeps a band-pass, sees the Welch spectrum update, and averages 1, 10 and 100 trials of an evoked bump to watch it emerge.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Changelog entry and model card. Assumptions: uniformly sampled, finite signals; biquads are linear time-invariant; Welch assumes stationarity within the window. References: the RBJ Audio EQ Cookbook (https://www.w3.org/TR/audio-eq-cookbook/), Welch 1967 via Wikipedia "Welch's method" (https://en.wikipedia.org/wiki/Welch%27s_method), "Phase locking value" (Lachaux et al. 1999), and the Universal Brain Model README's preprocessing table (https://github.com/facebookresearch/universal-brain).

## Reused existing code

- `fft_in_place`, `ifft_in_place` and `FftPlan` from `crates/simbiguity-math/src/fft.rs`
- `exp`, `ln` and `sin_cos` from `crates/simbiguity-math/src/float.rs`
- `Rng::normal` from `crates/simbiguity-core/src/rng.rs` (tests and demo noise only)
- Crate, bridge and demo layout of `crates/simbiguity-flocks/src/lib.rs`, `crates/simbiguity-flocks-wasm/src/lib.rs`, `site/demos/flocks/demo.js`
- Existing filters: `crates/simbiguity-audio/src/spatial.rs` and `crates/simbiguity-audio/src/impulse.rs` hold audio-specific filtering. Nothing general exists (searched for biquad, lowpass, welch, coherence). Moving audio onto this crate is a later, separate change.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `tone_above_nyquist_aliases` | 70 | exact | required | 130 Hz sampled at 200 Hz appears at 70 Hz |
| `butterworth_gain_at_cutoff` | 0.7071 | ±0.005 | required | 2nd-order low-pass, 30 Hz cutoff, 200 Hz rate |
| `notch_removes_mains_hum` | ≤ 0.01 | — | required | 50 Hz notch, Q 30, at 200 Hz: steady-state amplitude of a unit 50 Hz sine |
| `notch_keeps_alpha` | 1.0 | ±0.01 | required | same notch, gain at 10 Hz |
| `welch_power_matches_parseval` | 0.5 | ±1% | required | unit-amplitude 10 Hz sine, integrated PSD |
| `averaging_shrinks_noise_by_root_n` | 0.1 | ±0.01 | target | 100 trials of unit white noise, seeded |
| `identical_phases_lock_fully` | 1.0 | ±1e-6 | required | phase-locking value of a sine with itself |
| `robust_scaling_clips_a_spike` | ≤ 20 | — | required | 1000 samples with one 1e6 spike |
| `filtfilt_has_zero_phase` | 0 | ±1e-3 rad | required | 10 Hz sine through a 30 Hz low-pass, forward-backward |

## Scenarios to Demonstrate

- A clean 10 Hz rhythm, then hum and noise added until the trace is unreadable, then the notch and band-pass bring it back
- A 130 Hz tone at 200 Hz sampling: the "ghost" at 70 Hz
- One trial of an evoked bump (invisible) against 100 averaged (clear)
- Two signals drifting in and out of phase: the phase-locking value rising and falling