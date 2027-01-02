---
title: "Butterworth cascades match the bilinear-transform magnitude at every frequency: order 4 passes 0.0187772 at twice the cutoff, not just 1/√2 at it"
mode: backend
createdAt: "2027-01-02T00:30:18Z"
source: manual
---

## Summary

The signals toolkit's Butterworth cascades (`Cascade::butterworth_low_pass`, `butterworth_high_pass` and `butterworth_band_pass`, built from RBJ biquads with `butterworth_section_qs` in `crates/simbiguity-signals/src/filter.rs`) filter the signals demo and the rhythms engine's band power. The tests (`crates/simbiguity-signals/src/tests.rs`) pin only one point on the response: the gain at the cutoff frequency, 1/√2. They check it for a 2nd-order low-pass and a 4th-order high-pass. No test checks the response anywhere else, so a section Q in the wrong order, a wrong pole angle, or a cascade that doubles one stage would all pass.

The RBJ low-pass section is the bilinear transform of the analog prototype, pre-warped to the cutoff. So an order-N cascade has an exact closed-form magnitude at every frequency:

|H(f)| = 1 / √(1 + (tan(πf/f_s) / tan(πf_c/f_s))^(2N))

(Oppenheim & Schafer, *Discrete-Time Signal Processing*, 3rd ed., §7.3; Butterworth, *Wireless Engineer* 7, 1930). At f_s = 200 Hz and f_c = 30 Hz, the gain at twice the cutoff (60 Hz) is **0.135773** (order 2), **0.0187772** (order 4) and **0.00257371** (order 6). At the cutoff it is **0.7071068** for every even order. The zero-phase `filtfilt` squares the magnitude, so an order-4 `filtfilt` passes a cutoff-frequency sine at **0.5000**.

## Investigation

- **Why the closed form is exact here.** `Biquad::low_pass` computes its coefficients from `cos(w0)` and `α = sin(w0)/(2Q)`. That is the RBJ cookbook's bilinear map with s = cot(w0/2)·(z−1)/(z+1). It puts the analog cutoff at the digital f_c, and every other frequency at tan(πf/f_s)/tan(πf_c/f_s) in prototype units. So the `frequency_response` checks can hold to 1e-9. Only the time-domain checks, which have start-up transients, need a percentage band.
- **Section order.** `butterworth_section_qs` returns Q_k = 1/(2cos(π(2k+1)/(2N))). The product of section gains at f_c is ∏Q_k = 1/√2 only if that set of Qs is right. The off-cutoff values then distinguish a right set from a permutation that happens to give the same product.
- **`filtfilt` edges.** `filtfilt` pads by odd reflection. The steady-state amplitude is read from the middle half of a 20 s signal only, so the padding transient is excluded by construction.

## Key Decisions

- **The code changes, not the expected value.** Each expected gain is computed in the test from the closed form, and checked against the table to 1e-7. If a cascade misses, fix `butterworth_section_qs` or the biquad coefficients.
- **One file per concern.** `crates/simbiguity-signals/src/tests.rs` is already 619 lines. The new tests go in `crates/simbiguity-signals/src/butterworth_tests.rs`, registered with `#[cfg(test)] mod butterworth_tests;` in `crates/simbiguity-signals/src/lib.rs`.
- **No existing check loosens.** `butterworth_gain_at_cutoff`, `filtfilt_has_zero_phase`, `notch_removes_mains_hum` and `biquad_and_cascade_responses_and_errors` keep their tolerances. The rhythms engine's spectrum tests (`crates/simbiguity-rhythms`) must still pass unchanged.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-signals/src/butterworth_tests.rs` (new)

- `butterworth_low_pass_matches_bilinear_closed_form`: `Cascade::butterworth_low_pass(200, 30, N)` for N ∈ {2, 4, 6}, `gain_at` over f ∈ {15, 30, 60, 90} Hz against the closed form, as the worst relative error.
- `butterworth_order4_attenuates_twice_cutoff`: the order-4 gain at 60 Hz.
- `butterworth_cutoff_is_half_power_at_every_order`: the gain at f_c for N ∈ {2, 4, 6, 8}.
- `butterworth_order4_time_domain_matches_closed_form`: a unit 60 Hz sine (`sample_sine`) through `apply`, with steady amplitude √2·`rms` over the last half.
- `filtfilt_order4_passes_half_amplitude_at_cutoff`: a unit 30 Hz sine through `filtfilt`, with amplitude over the middle half.
- `butterworth_high_pass_mirrors_low_pass`: the high-pass gain at f against the closed form with the tan ratio inverted, for N = 4.

### 2. Capability text

**File**: `crates/simbiguity-signals/capabilities/rbj-biquad-filters-butterworth-cascades-and-zero-phase-filtfilt.toml`

Add Oppenheim & Schafer to `references`, state the closed form and the 0.0187772 value in `description`, and add the new tests to `proves`.

## Reused existing code

- `Cascade::{butterworth_low_pass, butterworth_high_pass, gain_at, apply}`, `filtfilt`, `BUTTERWORTH_Q` (`crates/simbiguity-signals/src/filter.rs`)
- `sample_sine` (`crates/simbiguity-signals/src/sampling.rs`), `rms` (`crates/simbiguity-signals/src/epochs.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `butterworth_order4_attenuates_twice_cutoff` | 0.0187772 | ±1e-7 | required | \|H(60 Hz)\|, order 4, f_s = 200, f_c = 30; 1/√(1 + (tan 0.3π / tan 0.15π)⁸) |
| `butterworth_low_pass_matches_bilinear_closed_form` | 0 | ≤ 1e-9 | required | worst relative error over orders 2/4/6 at 15/30/60/90 Hz |
| `butterworth_cutoff_is_half_power_at_every_order` | 0.7071068 | ±1e-9 | required | orders 2, 4, 6, 8 at f_c |
| `filtfilt_order4_passes_half_amplitude_at_cutoff` | 0.5000 | ±0.5% | required | zero-phase filtering squares \|H(f_c)\| |
| `butterworth_order4_time_domain_matches_closed_form` | 0.0187772 | ±1% | target | measured steady amplitude of a unit 60 Hz sine |
| `butterworth_high_pass_mirrors_low_pass` | 0 | ≤ 1e-9 | target | worst relative error, order-4 high-pass |

## Scenarios to Demonstrate

- The signals demo's filter view with the band-pass on: a 60 Hz test tone shrinks to about 2% while a 15 Hz tone passes almost untouched